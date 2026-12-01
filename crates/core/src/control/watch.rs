//! When a `Connect` or `Disconnect` that `ocui` started has its final reply (task 036): pure
//! functions of a [`WatchInput`], the menu model's snapshot after each message the Agent's
//! controller handles ([`crate::ui_model::UiModel::watch_input`]).
//!
//! [`connect_step`] for the Profile `p` (first matching row):
//!
//! | input | step |
//! | --- | --- |
//! | link `Down` | `Done(HelperDown)` |
//! | `Connected{p}` | `Done(Connected{already: false})` |
//! | `Connected{q ≠ p}` | `Done(Failed("connected to <q>"))` |
//! | a Quit waits | `Done(Failed("the Agent is quitting"))` |
//! | settled: link `Up` with `Idle` / `Exited` / `Suspended`, no click pending, no prompt, no trust flow, no sign-in, Reconnect view none or `GaveUp` | `Done(Failed(<status line>))`; the plain `Disconnected` line is `cancelled` |
//! | anything else | `Pending` |
//!
//! [`disconnect_step`] (first matching row): link `Down` → `Done(HelperDown)`; settled (as
//! above) → `Done(Disconnected{what})`; anything else → `Pending`.

use std::net::IpAddr;

use super::{ControlName, ControlReply, ReasonText, StopKind};
use crate::profile::{ProfileId, ProfileName};

/// The status line a settled connect that ended without a Tunnel or an error shows.
pub const PLAIN_DISCONNECTED: &str = "Disconnected";

/// The reason of a connect whose model settled with [`PLAIN_DISCONNECTED`].
pub const CANCELLED: &str = "cancelled";

/// The Tunnel as a watch sees it (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchLink {
    /// No answer from the Helper yet.
    Starting,
    /// The Helper could not be reached.
    Down,
    /// `Connected`.
    Connected {
        /// The Profile.
        profile_id: ProfileId,
        /// Its name, when listed.
        name: Option<ProfileName>,
        /// The address.
        ip: IpAddr,
    },
    /// `Idle`, `Exited` or `Suspended`.
    Ended,
    /// `Connecting`, `AwaitingOtp` or `Disconnecting`.
    Active,
}

/// The menu model's snapshot a watch reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchInput {
    /// The Tunnel.
    pub link: WatchLink,
    /// A Quit waits.
    pub quitting: bool,
    /// A click is pending, or the password prompt, the trust flow or a sign-in is open.
    pub busy: bool,
    /// The Reconnect policy's view is `Waiting`, `Offline`, `Attempting` or `Suspended`.
    pub reconnect_active: bool,
    /// The menu's status line.
    pub status: String,
}

impl WatchInput {
    /// `true` when nothing more happens without the user: the module table's "settled".
    #[must_use]
    pub const fn settled(&self) -> bool {
        matches!(self.link, WatchLink::Ended) && !self.busy && !self.reconnect_active
    }
}

/// A watch's answer (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchStep {
    /// Keep watching.
    Pending,
    /// Send this final reply and stop.
    Done(ControlReply),
}

/// The connect watch of `p` named `name` (the module table).
#[must_use]
pub fn connect_step(input: &WatchInput, p: ProfileId, name: &ControlName) -> WatchStep {
    match &input.link {
        WatchLink::Down => return WatchStep::Done(ControlReply::HelperDown {}),
        WatchLink::Connected { profile_id, ip, .. } if *profile_id == p => {
            return WatchStep::Done(ControlReply::Connected {
                profile_id: p,
                name: name.clone(),
                ip: *ip,
                already: false,
            });
        }
        WatchLink::Connected { name: other, .. } => {
            let other = other
                .as_ref()
                .map_or("another Profile", ProfileName::as_str);
            return WatchStep::Done(ControlReply::Failed {
                reason: ReasonText::lossy(&format!("connected to {other}")),
            });
        }
        WatchLink::Starting | WatchLink::Ended | WatchLink::Active => {}
    }
    if input.quitting {
        return WatchStep::Done(ControlReply::Failed {
            reason: ReasonText::lossy("the Agent is quitting"),
        });
    }
    if input.settled() {
        let text = if input.status == PLAIN_DISCONNECTED {
            CANCELLED
        } else {
            input.status.as_str()
        };
        return WatchStep::Done(ControlReply::Failed {
            reason: ReasonText::lossy(text),
        });
    }
    WatchStep::Pending
}

/// The disconnect watch of a `Disconnect` that stops `what` (the module docs).
#[must_use]
pub fn disconnect_step(input: &WatchInput, what: StopKind) -> WatchStep {
    if input.link == WatchLink::Down {
        return WatchStep::Done(ControlReply::HelperDown {});
    }
    if input.settled() {
        return WatchStep::Done(ControlReply::Disconnected { what });
    }
    WatchStep::Pending
}
