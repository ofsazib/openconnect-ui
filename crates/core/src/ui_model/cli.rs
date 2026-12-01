//! The `ocui` command-line companion's way into the menu model (task 036): a connect is the
//! click of the Profile's item, a disconnect the menu's Disconnect, each with a closed refusal
//! table, and [`UiModel::watch_input`] is what the control watches read.
//!
//! [`UiModel::on_cli_connect`] (first matching row): a Quit waits → `Quitting`; link `Starting`
//! → `AgentStarting`; link `Down` → `HelperDown`; the password prompt, the trust flow or a
//! sign-in is open → `Busy`; a click is pending → `AlreadyConnecting`; `Connected{p}` →
//! `AlreadyConnected`; `Connected{q ≠ p}` → `ConnectedToOther(q)`; `Connecting`, `AwaitingOtp`
//! or `Disconnecting` → `AlreadyConnecting`; the Reconnect view is `Waiting`, `Offline`,
//! `Attempting` or `Suspended` → `AlreadyConnecting`; `p` not listed → `NoSuchProfile`; else the
//! click of `p`'s item, which must give exactly `[Connect(p, c)]`; any other result (the item
//! disabled for a reason not above) → `Busy` with the model unchanged.
//!
//! [`UiModel::on_cli_disconnect`] (first matching row; every refusal returns no effect and
//! leaves the model unchanged):
//!
//! | # | condition | effects | result |
//! | --- | --- | --- | --- |
//! | 1 | a Quit waits | — | `Refused(Quitting)` |
//! | 2 | link `Starting` / `Down` | — | `Refused(AgentStarting)` / `HelperDown` |
//! | 2b | a click is pending that is not the running sign-in's own click, or a Disconnect click is needed (a Tunnel is active) while any click is pending | — | `Refused(Busy)` |
//! | 3 | Reconnect view `Waiting` / `Offline` / `Attempting` / `Suspended` of `p` | `CancelReconnect(p)`; `CloseUserPrompts` when the prompt, the trust flow or a code request (`AwaitingOtp`) is open; `CancelSignIn(c)` when a sign-in runs; a Disconnect click when a Tunnel is active | `Stopping(ReconnectCancelled)` |
//! | 4 | a sign-in runs (click `c`) | `CancelSignIn(c)` | `Stopping(ConnectCancelled)` |
//! | 5 | the prompt or the trust flow is open, or `AwaitingOtp` | `CloseUserPrompts`; a Disconnect click when a Tunnel is active | `Stopping(Disconnect)` with a Tunnel, else `Stopping(ConnectCancelled)` |
//! | 7 | a Tunnel is active (`Connecting`, `AwaitingOtp`, `Connected`, `Disconnecting`) | a Disconnect click | `Stopping(Disconnect)` |
//! | 8 | otherwise | — | `NotConnected` |

use std::net::IpAddr;
use std::time::Instant;

use super::{ClickId, Effect, InFlight, Link, MenuId, Pending, UiModel};
use crate::control::watch::{WatchInput, WatchLink};
use crate::control::{ActivateTarget, CliRefusal, StopKind};
use crate::ipc::TunnelState;
use crate::profile::ProfileId;
use crate::reconnect::ReconnectView;

/// How [`UiModel::on_cli_connect`] answered (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliConnect {
    /// The click of `p`'s item started: run these effects; the click's id.
    Start(ClickId, Vec<Effect>),
    /// `p` is already connected, at this address.
    AlreadyConnected(IpAddr),
    /// The link to the Helper is down.
    HelperDown,
    /// Refused, nothing changed; `ConnectedToOther` names the connected Profile.
    Refused(CliRefusal, Option<ProfileId>),
}

/// How [`UiModel::on_cli_disconnect`] answered (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliDisconnect {
    /// Run these effects; a watch waits for the end.
    Stopping(StopKind, Vec<Effect>),
    /// Nothing to stop.
    NotConnected,
    /// The link to the Helper is down.
    HelperDown,
    /// Refused, nothing changed.
    Refused(CliRefusal),
}

/// The click id of `effects` when they are exactly `[Connect(p, c)]`; `None` for every other
/// list (the default branch: `on_cli_connect` then refuses `Busy` and restores the model).
pub(super) fn connect_click_of(effects: &[Effect], p: ProfileId) -> Option<ClickId> {
    match effects {
        [Effect::Connect(q, click)] if *q == p => Some(*click),
        _ => None,
    }
}

impl UiModel {
    /// A second launch's `Activate { what }` (task 037), by this closed table: a Quit waits →
    /// nothing; `Settings` → the click of the Settings item (`[OpenSettings]` while it is
    /// enabled); `Menu` → `[ShowMenu]`.
    pub fn on_activate(&mut self, what: ActivateTarget, now: Instant) -> Vec<Effect> {
        if self.quitting.is_some() {
            return Vec::new();
        }
        match what {
            ActivateTarget::Settings => self.on_click(MenuId::Settings, now),
            ActivateTarget::Menu => vec![Effect::ShowMenu],
        }
    }

    /// The Reconnect policy's Profile while its view is `Waiting`, `Offline`, `Attempting` or
    /// `Suspended`.
    const fn reconnect_profile(&self) -> Option<ProfileId> {
        match self.reconnect {
            Some(
                ReconnectView::Waiting { profile_id, .. }
                | ReconnectView::Offline { profile_id, .. }
                | ReconnectView::Attempting { profile_id, .. }
                | ReconnectView::Suspended { profile_id },
            ) => Some(profile_id),
            Some(ReconnectView::GaveUp { .. }) | None => None,
        }
    }

    /// A connect from `ocui` of `p` (module docs).
    pub fn on_cli_connect(&mut self, p: ProfileId, now: Instant) -> CliConnect {
        if self.quitting.is_some() {
            return CliConnect::Refused(CliRefusal::Quitting, None);
        }
        let state = match &self.link {
            Link::Starting => return CliConnect::Refused(CliRefusal::AgentStarting, None),
            Link::Down => return CliConnect::HelperDown,
            Link::Up(s) => s.clone(),
        };
        if self.prompt_open.is_some() || self.trust_busy || self.signing_in.is_some() {
            return CliConnect::Refused(CliRefusal::Busy, None);
        }
        if self.pending.is_some() {
            return CliConnect::Refused(CliRefusal::AlreadyConnecting, None);
        }
        match state {
            TunnelState::Connected { profile_id, ip, .. } if profile_id == p => {
                return CliConnect::AlreadyConnected(ip);
            }
            TunnelState::Connected { profile_id, .. } => {
                return CliConnect::Refused(CliRefusal::ConnectedToOther, Some(profile_id));
            }
            TunnelState::Connecting { .. }
            | TunnelState::AwaitingOtp { .. }
            | TunnelState::Disconnecting {} => {
                return CliConnect::Refused(CliRefusal::AlreadyConnecting, None);
            }
            TunnelState::Idle {} | TunnelState::Exited { .. } | TunnelState::Suspended { .. } => {}
        }
        if self.reconnect_profile().is_some() {
            return CliConnect::Refused(CliRefusal::AlreadyConnecting, None);
        }
        if self.name(p).is_none() {
            return CliConnect::Refused(CliRefusal::NoSuchProfile, None);
        }
        let before = self.clone();
        let effects = self.on_click(MenuId::Profile(p), now);
        if let Some(click) = connect_click_of(&effects, p) {
            CliConnect::Start(click, effects)
        } else {
            *self = before;
            CliConnect::Refused(CliRefusal::Busy, None)
        }
    }

    /// A disconnect from `ocui` (module docs' table).
    pub fn on_cli_disconnect(&mut self) -> CliDisconnect {
        if self.quitting.is_some() {
            return CliDisconnect::Refused(CliRefusal::Quitting);
        }
        let state = match &self.link {
            Link::Starting => return CliDisconnect::Refused(CliRefusal::AgentStarting),
            Link::Down => return CliDisconnect::HelperDown,
            Link::Up(s) => s.clone(),
        };
        let sign_in = self.signing_in;
        let pending_other = self
            .pending
            .is_some_and(|InFlight { click, .. }| sign_in.is_none_or(|(_, c)| c != click));
        let tunnel = self.active_profile();
        // Row 2b: decided before any effect is built, so a refusal changes nothing.
        if pending_other || (tunnel.is_some() && self.pending.is_some()) {
            return CliDisconnect::Refused(CliRefusal::Busy);
        }
        let awaiting_otp = matches!(state, TunnelState::AwaitingOtp { .. });
        let prompts = self.prompt_open.is_some() || self.trust_busy || awaiting_otp;
        let reconnect = self.reconnect_profile();
        if reconnect.is_none() && sign_in.is_none() && !prompts && tunnel.is_none() {
            return CliDisconnect::NotConnected;
        }
        let mut effects = Vec::new();
        if let Some(r) = reconnect {
            effects.push(Effect::CancelReconnect(r));
        }
        if prompts {
            effects.push(Effect::CloseUserPrompts);
            self.prompt_open = None;
            self.trust_busy = false;
        }
        if let Some((_, c)) = sign_in {
            effects.push(Effect::CancelSignIn(c));
        }
        if let Some(a) = tunnel {
            let click = self.start_click(Pending::Disconnect(a));
            self.attempt = None;
            self.note = None;
            effects.push(Effect::Disconnect(a, click));
        }
        let what = if reconnect.is_some() {
            StopKind::ReconnectCancelled
        } else if tunnel.is_some() {
            StopKind::Disconnect
        } else {
            StopKind::ConnectCancelled
        };
        CliDisconnect::Stopping(what, effects)
    }

    /// The snapshot the control watches read (`crate::control::watch`).
    #[must_use]
    pub fn watch_input(&self, now: Instant) -> WatchInput {
        let link = match &self.link {
            Link::Starting => WatchLink::Starting,
            Link::Down => WatchLink::Down,
            Link::Up(TunnelState::Connected { profile_id, ip, .. }) => WatchLink::Connected {
                profile_id: *profile_id,
                name: self
                    .profiles
                    .iter()
                    .find(|e| e.id == *profile_id)
                    .map(|e| e.name.clone()),
                ip: *ip,
            },
            Link::Up(
                TunnelState::Idle {} | TunnelState::Exited { .. } | TunnelState::Suspended { .. },
            ) => WatchLink::Ended,
            Link::Up(
                TunnelState::Connecting { .. }
                | TunnelState::AwaitingOtp { .. }
                | TunnelState::Disconnecting {},
            ) => WatchLink::Active,
        };
        WatchInput {
            link,
            quitting: self.quitting.is_some(),
            busy: self.pending.is_some()
                || self.prompt_open.is_some()
                || self.trust_busy
                || self.signing_in.is_some(),
            reconnect_active: self.reconnect_profile().is_some(),
            status: self.view(now).status,
        }
    }

    /// The Profile whose name is `key` (lowercased, exact), among the listed ones.
    #[must_use]
    pub fn profile_by_key(&self, key: &str) -> Option<ProfileId> {
        self.profiles
            .iter()
            .find(|e| e.name.key() == key)
            .map(|e| e.id)
    }

    /// The Default Profile when it names a listed Profile (task 022).
    #[must_use]
    pub fn default_profile(&self) -> Option<ProfileId> {
        self.resolved_default()
    }

    /// The link to the Helper.
    #[must_use]
    pub const fn link_kind(&self) -> crate::control::HelperLink {
        match self.link {
            Link::Starting => crate::control::HelperLink::Starting,
            Link::Down => crate::control::HelperLink::Down,
            Link::Up(_) => crate::control::HelperLink::Up,
        }
    }
}
