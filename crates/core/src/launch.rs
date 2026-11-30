//! The connect-on-launch rule (task 022): whether the Agent starts a user Connect of the Default
//! Profile when it starts. Pure: no I/O, no clock; every input takes the time it needs.
//!
//! The Agent builds one [`LaunchRule`] at start from the settings read at start-up and the
//! Profile ids then listed, feeds it the first `Subscribe` state, the Reconnect policy's verdict
//! on that state ([`LaunchRule::on_policy`]: `policy_active` is `true` while the policy has a
//! run for a Profile: `Waiting`, `Attempting`, or task 014's `Suspended`, `Resuming`,
//! `Offline`) and time ([`LaunchRule::on_tick`]). States (closed):
//! `WaitingFirst { profile, deadline }`, `WaitingPolicy { profile, deadline }`, (task 023) `WaitingTrust { profile, deadline }`, `Done`; the
//! deadline is the start time + [`LAUNCH_DEADLINE`].
//!
//! | state | input | next | decision |
//! | --- | --- | --- | --- |
//! | (new) | `connect_on_launch` off, or no Default Profile | `Done` | `Skip(Off)` / `Skip(NoDefault)` |
//! | (new) | the Default Profile's id not in the start list | `Done` | `Skip(DefaultUnknown)` |
//! | (new) | the Default Profile listed, on | `WaitingFirst` | — |
//! | `WaitingFirst` | first state at `now > deadline` | `Done` | `Skip(HelperLate)` |
//! | `WaitingFirst` | first state `Connecting` / `Connected` / `AwaitingOtp` / `Disconnecting` | `Done` | `Skip(TunnelRunning)` |
//! | `WaitingFirst` | first state `Idle` / `Exited` / `Suspended` at `now ≤ deadline` | `WaitingPolicy` | — |
//! | `WaitingFirst`, `WaitingPolicy` | tick at `now ≥ deadline` | `Done` | `Skip(HelperLate)` |
//! | `WaitingPolicy{p}` | `policy_active = true` | `Done` | `Skip(PolicyResuming)` |
//! | `WaitingPolicy{p}` | `policy_active = false`, trust `false` | `Done` | `Connect(p)` |
//! | `WaitingPolicy{p}` | `policy_active = false`, trust `true` | `Done` | `Skip(Trusted)` |
//! | `WaitingPolicy{p, d}` | `policy_active = false`, trust unknown | `WaitingTrust{p, min(d, now + LAUNCH_TRUST_WAIT)}` | — |
//! | `WaitingTrust{p, d}` | `on_trust(on, now)`, `now < d` | `Done` | `Connect(p)` / `Skip(Trusted)` |
//! | `WaitingTrust{p, d}` | `on_trust(_, now)` or tick at `now ≥ d` | `Done` | `Skip(TrustLate)` |
//!
//! Trust (task 023): the last `on_trust(on, now)` value, kept in every state; `Some(false)` from
//! [`LaunchRule::new`] when the trusted list is empty. `WaitingTrust`'s deadline is the earlier of
//! the start deadline and the verdict time + [`LAUNCH_TRUST_WAIT`].
//!
//! Every other (state, input) pair changes nothing and decides nothing ([`Decision::Nothing`]),
//! so a rule gives at most one `Connect` in its life.

use std::time::{Duration, Instant};

use crate::ipc::TunnelState;
use crate::profile::ProfileId;
use crate::settings::AppSettings;

/// How long after start a first `Subscribe` state (and the policy's verdict on it) may come;
/// later, the launch connect is dropped.
pub const LAUNCH_DEADLINE: Duration = Duration::from_secs(60);

/// How long after the policy's verdict the rule waits for the first Trusted network verdict
/// (task 023); longer than the Agent's 2 s Wi-Fi read timeout.
pub const LAUNCH_TRUST_WAIT: Duration = Duration::from_secs(5);

/// Why no launch connect starts (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skip {
    /// `connect_on_launch` is off.
    Off,
    /// No Default Profile.
    NoDefault,
    /// The Default Profile's id names no listed Profile.
    DefaultUnknown,
    /// The first state shows a Tunnel connecting, awaiting a one-time code, connected or
    /// disconnecting.
    TunnelRunning,
    /// The Reconnect policy resumes the last drop (task 010).
    PolicyResuming,
    /// The Helper's first state or the policy's verdict did not come within 60 s of start.
    HelperLate,
    /// The settings or Profiles changed before the verdict (the Agent's re-check).
    SettingsChanged,
    /// The menu refused the Connect (not `Idle` / `Exited`, a click pending, a Quit waiting).
    NotIdle,
    /// The Mac is on a trusted network (task 023).
    Trusted,
    /// No Trusted network verdict came within [`LAUNCH_TRUST_WAIT`] (task 023).
    TrustLate,
}

impl Skip {
    /// The log tag.
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::NoDefault => "no_default",
            Self::DefaultUnknown => "default_unknown",
            Self::TunnelRunning => "tunnel_running",
            Self::PolicyResuming => "policy_resuming",
            Self::HelperLate => "helper_late",
            Self::SettingsChanged => "settings_changed",
            Self::NotIdle => "not_idle",
            Self::Trusted => "trusted_network",
            Self::TrustLate => "trust_late",
        }
    }
}

/// What the rule decided on an input (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Start a user Connect of this Profile.
    Connect(ProfileId),
    /// No connect; the rule is done.
    Skip(Skip),
    /// No change.
    Nothing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    WaitingFirst {
        profile: ProfileId,
        deadline: Instant,
    },
    WaitingPolicy {
        profile: ProfileId,
        deadline: Instant,
    },
    WaitingTrust {
        profile: ProfileId,
        deadline: Instant,
    },
    Done,
}

/// The rule (see the module docs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaunchRule {
    state: State,
    trust: Option<bool>,
}

impl LaunchRule {
    /// The rule for `settings` over the Profile ids `listed` at start, started at `started_at`,
    /// and its skip when it is done at once.
    #[must_use]
    pub fn new(
        settings: &AppSettings,
        listed: impl IntoIterator<Item = ProfileId>,
        started_at: Instant,
    ) -> (Self, Option<Skip>) {
        let trust = settings.trusted().is_empty().then_some(false);
        let done = |skip| {
            (
                Self {
                    state: State::Done,
                    trust,
                },
                Some(skip),
            )
        };
        let Some(choice) = settings.default_choice() else {
            return done(Skip::NoDefault);
        };
        if !choice.connect_on_launch() {
            return done(Skip::Off);
        }
        if settings.resolved(listed).is_none() {
            return done(Skip::DefaultUnknown);
        }
        (
            Self {
                state: State::WaitingFirst {
                    profile: choice.profile(),
                    deadline: started_at + LAUNCH_DEADLINE,
                },
                trust,
            },
            None,
        )
    }

    /// `true` once the rule has decided.
    #[must_use]
    pub const fn is_done(&self) -> bool {
        matches!(self.state, State::Done)
    }

    /// The deadline while the rule waits.
    #[must_use]
    pub const fn deadline(&self) -> Option<Instant> {
        match self.state {
            State::WaitingFirst { deadline, .. }
            | State::WaitingPolicy { deadline, .. }
            | State::WaitingTrust { deadline, .. } => Some(deadline),
            State::Done => None,
        }
    }

    fn finish(&mut self, skip: Skip) -> Decision {
        self.state = State::Done;
        Decision::Skip(skip)
    }

    /// The first `Subscribe` state since start, handled at `now`.
    pub fn on_first_state(&mut self, state: &TunnelState, now: Instant) -> Decision {
        let State::WaitingFirst { profile, deadline } = self.state else {
            return Decision::Nothing;
        };
        if now > deadline {
            return self.finish(Skip::HelperLate);
        }
        match state {
            // openconnect runs (an `AwaitingOtp` Tunnel waits for a one-time code, task 018).
            TunnelState::Connecting { .. }
            | TunnelState::Connected { .. }
            | TunnelState::AwaitingOtp { .. }
            | TunnelState::Disconnecting {} => self.finish(Skip::TunnelRunning),
            // No openconnect runs; the Reconnect policy decides about a resume (task 014 wakes a
            // `Suspended` Tunnel through it).
            TunnelState::Idle {} | TunnelState::Exited { .. } | TunnelState::Suspended { .. } => {
                self.state = State::WaitingPolicy { profile, deadline };
                Decision::Nothing
            }
        }
    }

    /// The Reconnect policy's verdict on the first state, at `now`.
    pub fn on_policy(&mut self, policy_active: bool, now: Instant) -> Decision {
        let State::WaitingPolicy { profile, deadline } = self.state else {
            return Decision::Nothing;
        };
        if policy_active {
            return self.finish(Skip::PolicyResuming);
        }
        match self.trust {
            Some(true) => self.finish(Skip::Trusted),
            Some(false) => {
                self.state = State::Done;
                Decision::Connect(profile)
            }
            None => {
                self.state = State::WaitingTrust {
                    profile,
                    deadline: deadline.min(now + LAUNCH_TRUST_WAIT),
                };
                Decision::Nothing
            }
        }
    }

    /// The Trusted network verdict `on` at `now` (task 023): kept in every state; decides in
    /// `WaitingTrust`.
    pub fn on_trust(&mut self, on: bool, now: Instant) -> Decision {
        self.trust = Some(on);
        let State::WaitingTrust { profile, deadline } = self.state else {
            return Decision::Nothing;
        };
        if now >= deadline {
            return self.finish(Skip::TrustLate);
        }
        if on {
            return self.finish(Skip::Trusted);
        }
        self.state = State::Done;
        Decision::Connect(profile)
    }

    /// Time passed: at the deadline a waiting rule is done.
    pub fn on_tick(&mut self, now: Instant) -> Decision {
        match self.deadline() {
            Some(deadline) if now >= deadline => {
                let skip = if matches!(self.state, State::WaitingTrust { .. }) {
                    Skip::TrustLate
                } else {
                    Skip::HelperLate
                };
                self.finish(skip)
            }
            _ => Decision::Nothing,
        }
    }
}

#[cfg(test)]
#[path = "launch_tests.rs"]
mod tests;
