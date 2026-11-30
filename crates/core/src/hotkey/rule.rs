//! The toggle rule (task 024): what one accepted press does, from the Tunnel state, the
//! Reconnect policy's view, whether a sign-in runs and the Default Profile.
//!
//! Rows, checked in this order (first match wins):
//!
//! 1. no Default Profile (unset, or naming no listed Profile) → [`ToggleAction::NoDefault`];
//! 2. a sign-in runs (020) → [`ToggleAction::CancelSignIn`];
//! 3. policy `Waiting`, `Offline` or `Attempting` of `p` → [`ToggleAction::CancelReconnect`];
//! 4. Helper link `Starting` or `Down` → `Nothing(HelperUnavailable)`;
//! 5. Tunnel `Connecting`, `AwaitingOtp` or `Connected` of `a` (any Profile) →
//!    [`ToggleAction::Disconnect`] of `a`;
//! 6. `Disconnecting` → `Nothing(Disconnecting)`;
//! 7. `Idle`, `Exited` or `Suspended` → [`ToggleAction::Connect`] of the Default Profile.
//!
//! [`TunnelPhase::of`] and [`PolicyPhase::of`] match every `TunnelState` and `ReconnectView`
//! variant with no wildcard arm, so a new variant fails to compile until it is placed.

use crate::ipc::TunnelState;
use crate::profile::ProfileId;
use crate::reconnect::ReconnectView;
use crate::ui_model::Link;

/// The Tunnel as the rule sees it (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TunnelPhase {
    /// The Helper link is `Starting` or `Down`.
    Unknown,
    /// `Idle`, `Exited` or `Suspended`.
    Idle,
    /// `Connecting`, `AwaitingOtp` or `Connected` of this Profile.
    Active(ProfileId),
    /// `Disconnecting`.
    Disconnecting,
}

impl TunnelPhase {
    /// The phase of `link`.
    #[must_use]
    pub const fn of(link: &Link) -> Self {
        match link {
            Link::Starting | Link::Down => Self::Unknown,
            Link::Up(state) => match state {
                TunnelState::Idle {}
                | TunnelState::Exited { .. }
                | TunnelState::Suspended { .. } => Self::Idle,
                TunnelState::Connecting { profile_id }
                | TunnelState::AwaitingOtp { profile_id }
                | TunnelState::Connected { profile_id, .. } => Self::Active(*profile_id),
                TunnelState::Disconnecting {} => Self::Disconnecting,
            },
        }
    }
}

/// The Reconnect policy as the rule sees it (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyPhase {
    /// No view, `Suspended` or `GaveUp`.
    Quiet,
    /// `Waiting`, `Offline` or `Attempting` of this Profile (the menu's `Cancel reconnect`).
    Pending(ProfileId),
}

impl PolicyPhase {
    /// The phase of `view`.
    #[must_use]
    pub const fn of(view: Option<ReconnectView>) -> Self {
        match view {
            Some(
                ReconnectView::Waiting { profile_id, .. }
                | ReconnectView::Offline { profile_id, .. }
                | ReconnectView::Attempting { profile_id, .. },
            ) => Self::Pending(profile_id),
            Some(ReconnectView::Suspended { .. } | ReconnectView::GaveUp { .. }) | None => {
                Self::Quiet
            }
        }
    }
}

/// The rule's inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToggleInput {
    /// The Default Profile, resolved against the listed Profiles.
    pub default: Option<ProfileId>,
    /// The Tunnel.
    pub tunnel: TunnelPhase,
    /// The Reconnect policy.
    pub policy: PolicyPhase,
    /// A sign-in runs.
    pub signing_in: bool,
}

/// Why a press does nothing (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NothingReason {
    /// The Helper link is not up.
    HelperUnavailable,
    /// The Tunnel is disconnecting.
    Disconnecting,
}

/// What a press does (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToggleAction {
    /// Nothing: no Default Profile (the menu shows its note).
    NoDefault,
    /// Cancel the running sign-in.
    CancelSignIn,
    /// Cancel the Reconnect policy of this Profile.
    CancelReconnect(ProfileId),
    /// User Disconnect of this active Tunnel.
    Disconnect(ProfileId),
    /// User connect of the Default Profile.
    Connect(ProfileId),
    /// Nothing, for this reason.
    Nothing(NothingReason),
}

impl ToggleAction {
    /// The action's tag, for logs.
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::NoDefault => "no_default",
            Self::CancelSignIn => "cancel_sign_in",
            Self::CancelReconnect(_) => "cancel_reconnect",
            Self::Disconnect(_) => "disconnect",
            Self::Connect(_) => "connect",
            Self::Nothing(NothingReason::HelperUnavailable) => "helper_unavailable",
            Self::Nothing(NothingReason::Disconnecting) => "disconnecting",
        }
    }
}

/// The rule (module docs).
#[must_use]
pub const fn toggle(input: ToggleInput) -> ToggleAction {
    let Some(default) = input.default else {
        return ToggleAction::NoDefault;
    };
    if input.signing_in {
        return ToggleAction::CancelSignIn;
    }
    if let PolicyPhase::Pending(p) = input.policy {
        return ToggleAction::CancelReconnect(p);
    }
    match input.tunnel {
        TunnelPhase::Unknown => ToggleAction::Nothing(NothingReason::HelperUnavailable),
        TunnelPhase::Active(a) => ToggleAction::Disconnect(a),
        TunnelPhase::Disconnecting => ToggleAction::Nothing(NothingReason::Disconnecting),
        TunnelPhase::Idle => ToggleAction::Connect(default),
    }
}

#[cfg(test)]
#[path = "rule_tests.rs"]
mod tests;
