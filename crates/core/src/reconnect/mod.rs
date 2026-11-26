//! The Reconnect policy (task 010): a pure state machine that decides when the Agent sends a
//! `Connect` after a Tunnel ended on its own. No I/O, no clock, no random source of its own:
//! every [`Policy::step`] takes the monotonic `now`, the wall time `wall` (Unix seconds) and a
//! [`RandomSource`]. The Agent's Reconnect policy driver (a tokio task) owns one `Policy`,
//! feeds it the inputs and carries out its [`Effect`]s.
//!
//! States (closed): `Idle`, `Waiting { attempt, until }`, `Attempting { attempt, auth }`,
//! `GaveUp { reason, attempts }`. Delays before attempt `n` are [`DELAYS_SECS`] indexed by the
//! failures so far (2, 4, 8, 16, 32, 60, 60, … s), each multiplied by a [`Factor`] in
//! [0.8, 1.2]. Delays are measured on the monotonic clock; only the budget uses wall time, and
//! every `wall − x` is a saturating subtraction (an `at` in the future or a wall clock set back
//! gives age 0).
//!
//! Before the table: a `State` input equal to the last one received is a re-sent state and is
//! ignored in every state; every other `State` input becomes the last one. `user_stopped` is
//! set by `UserDisconnect` / `Quit` and cleared by `UserConnect` and by a `Connecting` state.
//! `cancelled` is the [`CancelledDrop`] the user stopped with `Cancel reconnect`: [`Policy::new`]
//! takes the one the Agent loaded from its marker file (its only constructor), and `Cancel` in
//! `Waiting` / `Attempting` replaces it with the drop of the current run.
//!
//! Transitions (closed; every pair not listed changes nothing and returns no effect):
//!
//! | state | input | next | effects |
//! | --- | --- | --- | --- |
//! | `Idle`, `GaveUp` | `Exited{p, r, at, was_connected: true}`, `p` known, not `user_stopped`, `wall − at < 600`, `(p, at)` ≠ `cancelled` | `start(r)` (`drop`, or `resume` for the first state since start), `dropped_at = min(at, wall)`, the run's drop = `(p, at)` | per `start` |
//! | `GaveUp` | `Connecting`, `Connected`, `UserConnect`, `UserDisconnect`, `Quit` | `Idle` | — |
//! | `Waiting{p, n}` | `Tick`, `wall − dropped_at ≥ 600` | `GaveUp(BudgetExceeded, n − 1)` | — |
//! | `Waiting{p, n, until}` | `Tick`, `now ≥ until` | `Attempting{p, n, CookieFirst}` | `Attempt` |
//! | `Waiting` | `Connecting`, `Connected`, `Disconnecting` | `Idle` | — |
//! | `Waiting` | `UserConnect`, `UserDisconnect`, `Quit` | `Idle` | — |
//! | `Waiting` | `Cancel` | `Idle`, `cancelled` = the run's drop | `RememberCancel(drop)` |
//! | `Attempting{id}` | `Outcome{id, o}` | `Sent` → same (sent); `AlreadyConnected` → `Idle`; `NoPassword` / `KeychainLocked` / `KeychainDenied` → `GaveUp(that, n)`; `Failed(_)` → `fail` | per `fail` |
//! | `Attempting` | `Connected` | `Idle` | — |
//! | `Attempting{p}` | `Connecting{q ≠ p}`, `Disconnecting`, `Exited{q ≠ p}` | `Idle` | — |
//! | `Attempting{sent}` | `Idle` | `fail` | per `fail` |
//! | `Attempting{p, n, auth}` | `Exited{p, r}` | `CookieRejected` with `CookieFirst` → `Attempting{p, n, Password}`; `CookieRejected` with `Password` → `fail`; `AuthFailed` / `CertUntrusted` / `CertMismatch` → `GaveUp(r, n)`; `Exited{..}` → `fail` | `Attempt` (first case); per `fail` |
//! | `Attempting{id}` | `UserConnect`, `UserDisconnect`, `Quit` | `Idle` | `CancelAttempt(id)` |
//! | `Attempting{id}` | `Cancel` | `Idle`, `cancelled` = the run's drop | `CancelAttempt(id)`, `RememberCancel(drop)` |
//! | `Waiting`, `GaveUp` | `AwaitingOtp` (task 018) | `Idle` | — |
//! | `Attempting{p}` | `AwaitingOtp{p}` (task 018) | unchanged: paused (no timer runs in `Attempting`; no failure counted) | — |
//! | `Attempting{p}` | `AwaitingOtp{q ≠ p}` | `Idle` | — |
//! | `Attempting{p, n}` | `Exited{p, OtpTimeout}`, `Exited{p, UnexpectedPrompt}` (task 018) | `GaveUp(OtpNeeded, n)` | — |
//! | `Attempting{p, n, id}` | `OtpCancelled` (the code dialog's `Cancel`, task 018) | `GaveUp(OtpNeeded, n)` | `CancelAttempt(id)` |
//! | `Waiting{p}` | `ProfileGone(p)` | `Idle` (no marker, `user_stopped` unchanged) | — |
//! | `Attempting{p, id}` | `ProfileGone(p)` | `Idle` (no marker, `user_stopped` unchanged) | `CancelAttempt(id)` |
//!
//! `start(r)`: `Exited{..}` → `Waiting{p, 1}` after 2 s × factor; `CookieRejected` → an
//! immediate `Attempting{p, 1, Password}`; `AuthFailed` / `CertUntrusted` / `CertMismatch` →
//! `GaveUp(r, 0)`; `OtpTimeout` / `UnexpectedPrompt` → `GaveUp(OtpNeeded, 0)`. `fail`: one more failure; at [`MAX_FAILURES`] → `GaveUp(TooManyFailures)`;
//! else with the budget spent → `GaveUp(BudgetExceeded)`; else `Waiting` for the next delay.
//! A `Waiting` timer also fires at the monotonic budget hint; there wall time decides.
//!
//! Each state change logs one `reconnect_transition` line with the state kinds, the attempt
//! number and the reason kind only.

pub mod marker;
#[cfg(test)]
mod tests;

use std::time::{Duration, Instant};

pub use marker::CancelledDrop;

use crate::ipc::{ExitReason, TunnelState};
use crate::profile::ProfileId;

/// The base delay before an attempt, in seconds, indexed by the failures so far (the last
/// value repeats).
pub const DELAYS_SECS: [u64; 6] = [2, 4, 8, 16, 32, 60];
/// The failed attempts after which the policy gives up.
pub const MAX_FAILURES: u32 = 8;
/// The time since the drop, in wall seconds, after which the policy gives up.
pub const BUDGET_SECS: u64 = 600;

/// A jitter factor in permille: 800..=1200 by construction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Factor(u16);

impl Factor {
    /// The smallest factor (0.8).
    pub const MIN: u16 = 800;
    /// The largest factor (1.2).
    pub const MAX: u16 = 1200;

    /// The factor `permille / 1000`; `None` outside 800..=1200.
    #[must_use]
    pub const fn new(permille: u16) -> Option<Self> {
        if permille >= Self::MIN && permille <= Self::MAX {
            Some(Self(permille))
        } else {
            None
        }
    }

    /// The factor of a 32-bit random value: `800 + r · 401 / 2³²` (0 → 800, `u32::MAX` → 1200).
    #[must_use]
    pub const fn from_random(r: u32) -> Self {
        // reason: r · 401 < 2⁴¹ and the shift leaves 0..=400, which fits in u16.
        #[allow(clippy::cast_possible_truncation)]
        let step = ((r as u64 * 401) >> 32) as u16;
        Self(Self::MIN + step)
    }

    /// The factor in permille.
    #[must_use]
    pub const fn permille(self) -> u16 {
        self.0
    }

    /// `base_secs` seconds times the factor, in whole milliseconds.
    #[must_use]
    pub const fn apply(self, base_secs: u64) -> Duration {
        Duration::from_millis(base_secs * self.0 as u64)
    }
}

/// Where the policy takes its jitter factors from.
pub trait RandomSource: Send {
    /// The next factor.
    fn factor(&mut self) -> Factor;
}

/// What an attempt presents (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Auth {
    /// The stored Session cookie if there is one (`next_auth`), else the password.
    CookieFirst,
    /// The password (right after the gateway rejected the cookie).
    Password,
}

impl Auth {
    /// The kind, for logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::CookieFirst => "cookie_first",
            Self::Password => "password",
        }
    }
}

/// The id of one attempt. Only [`Policy`] makes one (each one more than the last), so an
/// outcome is matched to the attempt that caused it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AttemptId(u64);

/// Why the policy gave up (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GiveUpReason {
    /// [`MAX_FAILURES`] attempts failed.
    TooManyFailures,
    /// [`BUDGET_SECS`] passed since the drop.
    BudgetExceeded,
    /// The gateway rejected the credentials.
    AuthFailed,
    /// The server certificate was not trusted.
    CertUntrusted,
    /// No pinned Server fingerprint matched.
    CertMismatch,
    /// The Keychain holds no password for the Profile.
    NoPassword,
    /// The Keychain answered `Locked`.
    KeychainLocked,
    /// The Keychain answered `AccessDenied`.
    KeychainDenied,
    /// The gateway's code prompt was not answered (timed out, cancelled, or a prompt the
    /// Helper does not answer; task 018).
    OtpNeeded,
}

impl GiveUpReason {
    /// The kind, for logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::TooManyFailures => "TooManyFailures",
            Self::BudgetExceeded => "BudgetExceeded",
            Self::AuthFailed => "AuthFailed",
            Self::CertUntrusted => "CertUntrusted",
            Self::CertMismatch => "CertMismatch",
            Self::NoPassword => "NoPassword",
            Self::KeychainLocked => "KeychainLocked",
            Self::KeychainDenied => "KeychainDenied",
            Self::OtpNeeded => "OtpNeeded",
        }
    }

    /// The status-line text (closed table).
    #[must_use]
    pub const fn text(self) -> &'static str {
        match self {
            Self::TooManyFailures => "reconnect failed",
            Self::BudgetExceeded => "reconnect timed out",
            Self::AuthFailed => "authentication failed",
            Self::CertUntrusted => "server certificate not trusted",
            Self::CertMismatch => "server fingerprint mismatch",
            Self::NoPassword => "no saved password",
            Self::KeychainLocked => "Keychain locked",
            Self::KeychainDenied => "Keychain access denied",
            Self::OtpNeeded => "code needed",
        }
    }
}

/// Why an attempt failed in a way that counts (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailKind {
    /// The Helper could not be reached, closed the connection, timed out or answered
    /// something else.
    Unreachable,
    /// The Keychain answered `Other`, `InvalidInput` or `InvalidCookie`, or its read failed.
    KeychainError,
    /// The Helper refused with `OpenconnectUnavailable`.
    OpenconnectUnavailable,
    /// The Helper refused with `SpawnFailed`.
    SpawnFailed,
    /// The attempt task ended without an outcome (it panicked or was dropped).
    TaskEnded,
}

/// How an attempt's `Connect` ended on the Agent's side (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttemptOutcome {
    /// The Helper accepted it; the stream reports what follows.
    Sent,
    /// The Helper answered `AlreadyConnected`: another connect won.
    AlreadyConnected,
    /// The Keychain holds no password.
    NoPassword,
    /// The Keychain answered `Locked`.
    KeychainLocked,
    /// The Keychain answered `AccessDenied`.
    KeychainDenied,
    /// A failure that counts.
    Failed(FailKind),
}

impl AttemptOutcome {
    /// The kind, for logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Sent => "sent",
            Self::AlreadyConnected => "already_connected",
            Self::NoPassword => "no_password",
            Self::KeychainLocked => "keychain_locked",
            Self::KeychainDenied => "keychain_denied",
            Self::Failed(FailKind::Unreachable) => "unreachable",
            Self::Failed(FailKind::KeychainError) => "keychain_error",
            Self::Failed(FailKind::OpenconnectUnavailable) => "openconnect_unavailable",
            Self::Failed(FailKind::SpawnFailed) => "spawn_failed",
            Self::Failed(FailKind::TaskEnded) => "task_ended",
        }
    }
}

/// The policy's state (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// Nothing to do.
    Idle,
    /// Attempt `attempt` of Profile `profile_id` starts at `until`.
    Waiting {
        /// The Profile.
        profile_id: ProfileId,
        /// The attempt number (failures so far + 1).
        attempt: u32,
        /// When it starts (monotonic).
        until: Instant,
    },
    /// Attempt `attempt` runs.
    Attempting {
        /// The Profile.
        profile_id: ProfileId,
        /// The attempt number.
        attempt: u32,
        /// What it presents.
        auth: Auth,
        /// Its id.
        id: AttemptId,
        /// `true` once the Helper accepted its `Connect`.
        sent: bool,
    },
    /// The policy stopped for `reason` after `attempts` counted attempts.
    GaveUp {
        /// Why.
        reason: GiveUpReason,
        /// The counted attempts that ended.
        attempts: u32,
    },
}

impl State {
    /// The kind, for logs.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Waiting { .. } => "Waiting",
            Self::Attempting { .. } => "Attempting",
            Self::GaveUp { .. } => "GaveUp",
        }
    }

    const fn attempt(&self) -> Option<u32> {
        match self {
            Self::Idle => None,
            Self::Waiting { attempt, .. } | Self::Attempting { attempt, .. } => Some(*attempt),
            Self::GaveUp { attempts, .. } => Some(*attempts),
        }
    }
}

/// What the policy reacts to (closed list).
#[derive(Debug, Clone, Copy)]
pub enum Input<'a> {
    /// A Tunnel state from the `Subscribe` stream.
    State {
        /// The state.
        state: &'a TunnelState,
        /// Whether its Profile id (if any) is a known Profile.
        known: bool,
        /// `true` for the first state since the Agent started.
        first: bool,
    },
    /// The user started a Connect.
    UserConnect,
    /// The user disconnected.
    UserDisconnect,
    /// The user quit (`Disconnect and Quit`, or the app exits).
    Quit,
    /// The user chose `Cancel reconnect`.
    Cancel,
    /// The timer at [`Policy::deadline`] fired (or any time passed).
    Tick,
    /// This Profile is no longer in the Profile store (deleted in Settings).
    ProfileGone(ProfileId),
    /// The user cancelled the code dialog (task 018).
    OtpCancelled,
    /// An attempt ended on the Agent's side.
    Outcome {
        /// The attempt.
        id: AttemptId,
        /// How it ended.
        outcome: AttemptOutcome,
    },
}

/// What the driver does (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Start attempt `id`: read the secret by `auth`, send `Connect` for `profile_id`.
    Attempt {
        /// The attempt.
        id: AttemptId,
        /// Its number (for logs).
        attempt: u32,
        /// The Profile.
        profile_id: ProfileId,
        /// What it presents.
        auth: Auth,
    },
    /// Stop attempt `id` before it opens the socket, if it hasn't yet.
    CancelAttempt(AttemptId),
    /// Write this drop as the cancelled-drop marker (the user chose `Cancel reconnect`).
    RememberCancel(CancelledDrop),
}

/// What the menu shows of the policy (the states other than `Idle`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReconnectView {
    /// Attempt `attempt` of `profile_id` starts at `until`.
    Waiting {
        /// The Profile.
        profile_id: ProfileId,
        /// The attempt number.
        attempt: u32,
        /// When it starts (monotonic).
        until: Instant,
    },
    /// Attempt `attempt` of `profile_id` runs.
    Attempting {
        /// The Profile.
        profile_id: ProfileId,
        /// The attempt number.
        attempt: u32,
    },
    /// The policy gave up.
    GaveUp {
        /// Why.
        reason: GiveUpReason,
        /// The counted attempts that ended.
        attempts: u32,
    },
}

/// Why a transition happened, for logs (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
    Drop,
    Resume,
    Timer,
    Budget,
    Connected,
    AlreadyConnected,
    CookieRejected,
    Failed,
    GiveUp,
    UserConnect,
    UserDisconnect,
    Quit,
    Cancel,
    ProfileGone,
    OtherTunnel,
}

impl Why {
    const fn kind(self) -> &'static str {
        match self {
            Self::Drop => "drop",
            Self::Resume => "resume",
            Self::Timer => "timer",
            Self::Budget => "budget",
            Self::Connected => "connected",
            Self::AlreadyConnected => "already_connected",
            Self::CookieRejected => "cookie_rejected",
            Self::Failed => "failed",
            Self::GiveUp => "give_up",
            Self::UserConnect => "user_connect",
            Self::UserDisconnect => "user_disconnect",
            Self::Quit => "quit",
            Self::Cancel => "cancel",
            Self::ProfileGone => "profile_gone",
            Self::OtherTunnel => "other_tunnel",
        }
    }
}

type Step = (Option<Why>, Vec<Effect>);

const NOTHING: Step = (None, Vec::new());

/// The Reconnect policy. See the module docs.
#[derive(Debug, Clone)]
pub struct Policy {
    state: State,
    failures: u32,
    dropped_at: u64,
    budget_hint: Option<Instant>,
    last: Option<TunnelState>,
    user_stopped: bool,
    next_id: u64,
    run_drop: Option<CancelledDrop>,
    cancelled: Option<CancelledDrop>,
}

impl Policy {
    /// A policy in `Idle` that never starts for the drop `cancelled` (the marker the Agent
    /// loaded; `None` when there is none or it could not be read).
    #[must_use]
    pub const fn new(cancelled: Option<CancelledDrop>) -> Self {
        Self {
            state: State::Idle,
            failures: 0,
            dropped_at: 0,
            budget_hint: None,
            last: None,
            user_stopped: false,
            next_id: 0,
            run_drop: None,
            cancelled,
        }
    }

    /// The drop the policy won't start for (see [`Policy::new`] and `Cancel`).
    #[must_use]
    pub const fn cancelled(&self) -> Option<CancelledDrop> {
        self.cancelled
    }

    /// The state.
    #[must_use]
    pub const fn state(&self) -> &State {
        &self.state
    }

    /// What the menu shows; `None` in `Idle`.
    #[must_use]
    pub const fn view(&self) -> Option<ReconnectView> {
        match self.state {
            State::Idle => None,
            State::Waiting {
                profile_id,
                attempt,
                until,
            } => Some(ReconnectView::Waiting {
                profile_id,
                attempt,
                until,
            }),
            State::Attempting {
                profile_id,
                attempt,
                ..
            } => Some(ReconnectView::Attempting {
                profile_id,
                attempt,
            }),
            State::GaveUp { reason, attempts } => Some(ReconnectView::GaveUp { reason, attempts }),
        }
    }

    /// When the driver must feed [`Input::Tick`]: in `Waiting`, the earlier of the attempt time
    /// and the budget hint; otherwise `None`.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        match self.state {
            State::Waiting { until, .. } => {
                Some(self.budget_hint.map_or(until, |hint| hint.min(until)))
            }
            State::Idle | State::Attempting { .. } | State::GaveUp { .. } => None,
        }
    }

    /// Feeds one input; returns the effects in order.
    pub fn step(
        &mut self,
        input: Input<'_>,
        now: Instant,
        wall: u64,
        rng: &mut dyn RandomSource,
    ) -> Vec<Effect> {
        let from = self.state.clone();
        let (why, effects) = self.apply(input, now, wall, rng);
        if let Some(why) = why {
            let attempt = self.state.attempt().or(from.attempt()).unwrap_or(0);
            tracing::info!(
                event = "reconnect_transition",
                from = from.kind(),
                to = self.state.kind(),
                attempt,
                reason = why.kind(),
            );
        }
        effects
    }

    fn apply(
        &mut self,
        input: Input<'_>,
        now: Instant,
        wall: u64,
        rng: &mut dyn RandomSource,
    ) -> Step {
        match input {
            Input::State {
                state,
                known,
                first,
            } => {
                if self.last.as_ref() == Some(state) {
                    return NOTHING;
                }
                self.last = Some(state.clone());
                if matches!(state, TunnelState::Connecting { .. }) {
                    self.user_stopped = false;
                }
                self.on_state(state, known, first, now, wall, rng)
            }
            Input::UserConnect => {
                self.user_stopped = false;
                self.stop(Why::UserConnect, true)
            }
            Input::UserDisconnect => {
                self.user_stopped = true;
                self.stop(Why::UserDisconnect, true)
            }
            Input::Quit => {
                self.user_stopped = true;
                self.stop(Why::Quit, true)
            }
            Input::Cancel => self.cancel(),
            Input::ProfileGone(gone) => match self.state {
                State::Waiting { profile_id, .. } | State::Attempting { profile_id, .. }
                    if profile_id == gone =>
                {
                    self.stop(Why::ProfileGone, false)
                }
                _ => NOTHING,
            },
            Input::OtpCancelled => match self.state {
                State::Attempting { attempt, id, .. } => {
                    let (why, mut effects) = self.give_up(GiveUpReason::OtpNeeded, attempt);
                    effects.insert(0, Effect::CancelAttempt(id));
                    (why, effects)
                }
                State::Idle | State::Waiting { .. } | State::GaveUp { .. } => NOTHING,
            },
            Input::Tick => self.on_tick(now, wall),
            Input::Outcome { id, outcome } => self.on_outcome(id, outcome, now, wall, rng),
        }
    }

    /// `Waiting` / `Attempting` → `Idle` (with `CancelAttempt`); `GaveUp` → `Idle` when
    /// `clears_gave_up`.
    fn stop(&mut self, why: Why, clears_gave_up: bool) -> Step {
        match self.state {
            State::Waiting { .. } => {
                self.state = State::Idle;
                (Some(why), Vec::new())
            }
            State::Attempting { id, .. } => {
                self.state = State::Idle;
                (Some(why), vec![Effect::CancelAttempt(id)])
            }
            State::GaveUp { .. } if clears_gave_up => {
                self.state = State::Idle;
                (Some(why), Vec::new())
            }
            State::GaveUp { .. } | State::Idle => NOTHING,
        }
    }

    /// `Waiting` / `Attempting` → `Idle` (with `CancelAttempt`), and the run's drop becomes
    /// `cancelled` (`RememberCancel`); `Idle` and `GaveUp` stay.
    fn cancel(&mut self) -> Step {
        let (why, mut effects) = self.stop(Why::Cancel, false);
        if why.is_some()
            && let Some(run) = self.run_drop
        {
            self.cancelled = Some(run);
            effects.push(Effect::RememberCancel(run));
        }
        (why, effects)
    }

    fn go_idle(&mut self, why: Why) -> Step {
        self.state = State::Idle;
        (Some(why), Vec::new())
    }

    fn on_state(
        &mut self,
        state: &TunnelState,
        known: bool,
        first: bool,
        now: Instant,
        wall: u64,
        rng: &mut dyn RandomSource,
    ) -> Step {
        match (&self.state, state) {
            (
                State::Idle | State::GaveUp { .. },
                TunnelState::Exited {
                    profile_id,
                    reason,
                    at,
                    was_connected,
                },
            ) => {
                let age = wall.saturating_sub(*at);
                let this = CancelledDrop::new(*profile_id, *at);
                if *was_connected
                    && known
                    && !self.user_stopped
                    && age < BUDGET_SECS
                    && self.cancelled != Some(this)
                {
                    let why = if first { Why::Resume } else { Why::Drop };
                    self.start(*profile_id, reason, *at, why, now, wall, rng)
                } else {
                    NOTHING
                }
            }
            (
                State::GaveUp { .. } | State::Waiting { .. } | State::Attempting { .. },
                TunnelState::Connected { .. },
            ) => self.go_idle(Why::Connected),
            (
                State::GaveUp { .. } | State::Waiting { .. },
                TunnelState::Connecting { .. } | TunnelState::AwaitingOtp { .. },
            )
            | (State::Waiting { .. } | State::Attempting { .. }, TunnelState::Disconnecting {}) => {
                self.go_idle(Why::OtherTunnel)
            }
            (
                State::Attempting { profile_id, .. },
                TunnelState::Connecting { profile_id: q }
                | TunnelState::AwaitingOtp { profile_id: q },
            ) => {
                if q == profile_id {
                    NOTHING
                } else {
                    self.go_idle(Why::OtherTunnel)
                }
            }
            (
                State::Attempting {
                    profile_id, sent, ..
                },
                TunnelState::Idle {},
            ) => {
                if *sent {
                    let p = *profile_id;
                    self.fail(p, now, wall, rng)
                } else {
                    NOTHING
                }
            }
            (
                State::Attempting {
                    profile_id,
                    attempt,
                    auth,
                    ..
                },
                TunnelState::Exited {
                    profile_id: q,
                    reason,
                    ..
                },
            ) => {
                let (p, n, auth) = (*profile_id, *attempt, *auth);
                if *q != p {
                    return self.go_idle(Why::OtherTunnel);
                }
                // One arm for every exit reason; no `_` arm (a new reason must be placed here).
                match reason {
                    ExitReason::CookieRejected => match auth {
                        Auth::CookieFirst => {
                            self.attempt(p, n, Auth::Password, Why::CookieRejected)
                        }
                        Auth::Password => self.fail(p, now, wall, rng),
                    },
                    ExitReason::Exited { .. } => self.fail(p, now, wall, rng),
                    ExitReason::AuthFailed => self.give_up(GiveUpReason::AuthFailed, n),
                    ExitReason::CertUntrusted { .. } => {
                        self.give_up(GiveUpReason::CertUntrusted, n)
                    }
                    ExitReason::CertMismatch { .. } => self.give_up(GiveUpReason::CertMismatch, n),
                    ExitReason::OtpTimeout | ExitReason::UnexpectedPrompt => {
                        self.give_up(GiveUpReason::OtpNeeded, n)
                    }
                }
            }
            // Every other pair: no change (module table).
            (State::Idle, _)
            | (State::GaveUp { .. }, TunnelState::Idle {} | TunnelState::Disconnecting {})
            | (State::Waiting { .. }, TunnelState::Idle {} | TunnelState::Exited { .. }) => NOTHING,
        }
    }

    fn on_tick(&mut self, now: Instant, wall: u64) -> Step {
        let State::Waiting {
            profile_id,
            attempt,
            until,
        } = self.state
        else {
            return NOTHING;
        };
        let age = wall.saturating_sub(self.dropped_at);
        if age >= BUDGET_SECS {
            self.state = State::GaveUp {
                reason: GiveUpReason::BudgetExceeded,
                attempts: self.failures,
            };
            return (Some(Why::Budget), Vec::new());
        }
        if now >= until {
            return self.attempt(profile_id, attempt, Auth::CookieFirst, Why::Timer);
        }
        if self.budget_hint.is_some_and(|hint| hint <= now) {
            self.budget_hint = Some(now + Duration::from_secs(BUDGET_SECS - age));
        }
        NOTHING
    }

    fn on_outcome(
        &mut self,
        id: AttemptId,
        outcome: AttemptOutcome,
        now: Instant,
        wall: u64,
        rng: &mut dyn RandomSource,
    ) -> Step {
        let State::Attempting {
            profile_id,
            attempt,
            id: current,
            ..
        } = self.state
        else {
            return NOTHING;
        };
        if current != id {
            return NOTHING;
        }
        // One arm per outcome; no `_` arm.
        match outcome {
            AttemptOutcome::Sent => {
                if let State::Attempting { sent, .. } = &mut self.state {
                    *sent = true;
                }
                NOTHING
            }
            AttemptOutcome::AlreadyConnected => self.go_idle(Why::AlreadyConnected),
            AttemptOutcome::NoPassword => self.give_up(GiveUpReason::NoPassword, attempt),
            AttemptOutcome::KeychainLocked => self.give_up(GiveUpReason::KeychainLocked, attempt),
            AttemptOutcome::KeychainDenied => self.give_up(GiveUpReason::KeychainDenied, attempt),
            AttemptOutcome::Failed(_) => self.fail(profile_id, now, wall, rng),
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "the step's inputs plus the drop's fields"
    )]
    fn start(
        &mut self,
        profile_id: ProfileId,
        reason: &ExitReason,
        at: u64,
        why: Why,
        now: Instant,
        wall: u64,
        rng: &mut dyn RandomSource,
    ) -> Step {
        self.failures = 0;
        self.run_drop = Some(CancelledDrop::new(profile_id, at));
        self.dropped_at = at.min(wall);
        let age = wall.saturating_sub(self.dropped_at);
        self.budget_hint = Some(now + Duration::from_secs(BUDGET_SECS.saturating_sub(age)));
        match reason {
            ExitReason::Exited { .. } => {
                self.wait(profile_id, now, rng);
                (Some(why), Vec::new())
            }
            ExitReason::CookieRejected => self.attempt(profile_id, 1, Auth::Password, why),
            ExitReason::AuthFailed => self.gave_up_at_drop(GiveUpReason::AuthFailed, why),
            ExitReason::CertUntrusted { .. } => {
                self.gave_up_at_drop(GiveUpReason::CertUntrusted, why)
            }
            ExitReason::CertMismatch { .. } => {
                self.gave_up_at_drop(GiveUpReason::CertMismatch, why)
            }
            ExitReason::OtpTimeout | ExitReason::UnexpectedPrompt => {
                self.gave_up_at_drop(GiveUpReason::OtpNeeded, why)
            }
        }
    }

    fn gave_up_at_drop(&mut self, reason: GiveUpReason, why: Why) -> Step {
        self.state = State::GaveUp {
            reason,
            attempts: 0,
        };
        (Some(why), Vec::new())
    }

    fn wait(&mut self, profile_id: ProfileId, now: Instant, rng: &mut dyn RandomSource) {
        let index = usize::try_from(self.failures)
            .unwrap_or(usize::MAX)
            .min(DELAYS_SECS.len() - 1);
        let delay = rng.factor().apply(DELAYS_SECS[index]);
        self.state = State::Waiting {
            profile_id,
            attempt: self.failures.saturating_add(1),
            until: now + delay,
        };
    }

    fn attempt(&mut self, profile_id: ProfileId, attempt: u32, auth: Auth, why: Why) -> Step {
        self.next_id = self.next_id.wrapping_add(1);
        let id = AttemptId(self.next_id);
        self.state = State::Attempting {
            profile_id,
            attempt,
            auth,
            id,
            sent: false,
        };
        (
            Some(why),
            vec![Effect::Attempt {
                id,
                attempt,
                profile_id,
                auth,
            }],
        )
    }

    fn give_up(&mut self, reason: GiveUpReason, attempts: u32) -> Step {
        self.state = State::GaveUp { reason, attempts };
        (Some(Why::GiveUp), Vec::new())
    }

    fn fail(
        &mut self,
        profile_id: ProfileId,
        now: Instant,
        wall: u64,
        rng: &mut dyn RandomSource,
    ) -> Step {
        self.failures = self.failures.saturating_add(1);
        if self.failures >= MAX_FAILURES {
            return self.give_up(GiveUpReason::TooManyFailures, self.failures);
        }
        if wall.saturating_sub(self.dropped_at) >= BUDGET_SECS {
            return self.give_up(GiveUpReason::BudgetExceeded, self.failures);
        }
        self.wait(profile_id, now, rng);
        (Some(Why::Failed), Vec::new())
    }
}
