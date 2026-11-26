//! The menu-bar view model (task 009): one state value, [`UiModel`], updated by messages, and a
//! pure function from it to what the tray renders ([`View`]). No OS call, no clock: every handler
//! takes the time it needs.
//!
//! Inputs: the Profiles, the link to the Helper ([`Link`]: `Starting` until the first answer,
//! `Down`, or `Up` with the Tunnel state the `Subscribe` stream reported), the last exit reason,
//! the last [`Notice`] and the click in flight ([`Pending`]).
//!
//! Status line and icon (closed table, first matching row):
//!
//! | input | icon | status |
//! | --- | --- | --- |
//! | `Starting` | `Disconnected` | `Starting…` |
//! | `Down` | `Error` | `Helper not running` |
//! | `Connecting` | `Connecting` (animated) | `Connecting to <name>…` / `Connecting (unknown Profile)…` |
//! | `Connected` | `Connected` | `<name> · <ip> · up 1h 23m` / `Connected (unknown Profile)` |
//! | `Disconnecting` | `Disconnected` | `Disconnecting…` |
//! | `Idle`/`Exited` with a notice | `Error` for `Error:` notices, else `Disconnected` | the notice text |
//! | `Idle`/`Exited` with a last exit reason | `Error` | `Error: <reason text>` |
//! | `Idle`/`Exited` otherwise | `Disconnected` | `Disconnected` |
//!
//! A Profile is active only when its id equals the Tunnel state's id (`Connecting`,
//! `Connected`; for `Disconnecting`, which carries no id, the last active id); never by name.
//! Profile items: all disabled while `Starting`, `Down`, a click is pending, or a Quit waits;
//! while a Tunnel is connecting, connected or disconnecting only the active one is enabled, with
//! a checkmark and the label `Disconnect <name>`; otherwise all are enabled. A click is checked
//! against the current view: a disabled or absent item does nothing.

pub mod action;
pub mod text;
pub mod view;

#[cfg(test)]
mod tests;

use std::time::{Duration, Instant};

pub use action::MenuId;
pub use text::{Notice, anchor, reason_text, uptime_text};
pub use view::{AnimFrame, IconKind, ItemSpec, View};

use crate::ipc::{ExitReason, TunnelState};
use crate::profile::{Profile, ProfileId, ProfileName};

/// How long after start the tray item appears when the Helper has not answered yet.
pub const TRAY_DEADLINE: Duration = Duration::from_secs(5);
/// How long `Disconnect and Quit` waits for `Idle` or `Exited`.
pub const QUIT_WAIT: Duration = Duration::from_secs(20);
/// The connecting icon's frame step.
pub const ANIM_STEP: Duration = Duration::from_millis(500);
/// The uptime text's step.
pub const UPTIME_STEP: Duration = Duration::from_secs(60);

/// The placeholder label with zero Profiles.
pub const NO_PROFILES: &str = "No Profiles — open Settings…";
/// The placeholder label when the Profiles could not be read.
pub const PROFILES_UNREADABLE: &str = "Profiles could not be read";

/// A Profile as the menu shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileEntry {
    /// The id.
    pub id: ProfileId,
    /// The name.
    pub name: ProfileName,
}

impl ProfileEntry {
    /// The entry of `profile`.
    #[must_use]
    pub fn of(profile: &Profile) -> Self {
        Self {
            id: profile.id(),
            name: profile.fields().name().clone(),
        }
    }
}

/// The link to the Helper (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// No answer yet since start.
    Starting,
    /// The last attempt failed.
    Down,
    /// Subscribed; the last reported Tunnel state.
    Up(TunnelState),
}

/// A user click whose result has not arrived yet (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pending {
    /// A Connect of this Profile.
    Connect(ProfileId),
    /// A Disconnect.
    Disconnect,
}

/// What the caller does after a message (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Start a user Connect of this Profile.
    Connect(ProfileId),
    /// Send `Disconnect` (and the keeper's `UserDisconnect` for this Profile).
    Disconnect(ProfileId),
    /// Open the log folder.
    OpenLogs,
    /// Ask the Quit question.
    AskQuit,
    /// Leave with this exit status.
    Exit(u8),
    /// Log that `Disconnect and Quit` stopped waiting.
    WarnQuitTimeout,
}

/// The answer to the Quit question (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitChoice {
    /// `Disconnect and Quit`.
    DisconnectAndQuit,
    /// `Quit and Keep VPN Running`.
    KeepRunning,
    /// `Cancel`.
    Cancel,
}

/// How a user Connect ended on the Agent's side (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectOutcome {
    /// The Helper accepted it; the stream reports the state.
    Sent,
    /// The Helper answered `AlreadyConnected`: the stream's state wins, no error.
    AlreadyConnected,
    /// Nothing was started; show this notice.
    Notice(Notice),
    /// The command failed; the link state decides what is shown.
    Failed,
}

/// The menu's one state value. See the module docs.
#[derive(Debug, Clone)]
pub struct UiModel {
    profiles: Vec<ProfileEntry>,
    unreadable: bool,
    link: Link,
    last_active: Option<ProfileId>,
    last_error: Option<ExitReason>,
    notice: Option<Notice>,
    pending: Option<Pending>,
    anchor: Option<(ProfileId, u64, Instant)>,
    anim_start: Option<Instant>,
    quitting: Option<Instant>,
    started_at: Instant,
}

impl UiModel {
    /// A model at start (`Starting`) with `profiles`; `unreadable` when they could not be read.
    #[must_use]
    pub fn new(profiles: Vec<ProfileEntry>, unreadable: bool, started_at: Instant) -> Self {
        let mut model = Self {
            profiles: Vec::new(),
            unreadable: false,
            link: Link::Starting,
            last_active: None,
            last_error: None,
            notice: None,
            pending: None,
            anchor: None,
            anim_start: None,
            quitting: None,
            started_at,
        };
        model.set_profiles(profiles, unreadable);
        model
    }

    /// Replaces the Profiles (sorted by the lowercased name, then id).
    pub fn set_profiles(&mut self, mut profiles: Vec<ProfileEntry>, unreadable: bool) {
        profiles.sort_by(|a, b| a.name.key().cmp(&b.name.key()).then(a.id.cmp(&b.id)));
        self.profiles = profiles;
        self.unreadable = unreadable;
    }

    /// The link.
    #[must_use]
    pub const fn link(&self) -> &Link {
        &self.link
    }

    /// The click in flight.
    #[must_use]
    pub const fn pending(&self) -> Option<Pending> {
        self.pending
    }

    fn state(&self) -> Option<&TunnelState> {
        match &self.link {
            Link::Up(s) => Some(s),
            Link::Starting | Link::Down => None,
        }
    }

    /// `true` while a Tunnel is connecting or connected (the Quit question is asked).
    fn tunnel_up(&self) -> bool {
        matches!(
            self.state(),
            Some(TunnelState::Connecting { .. } | TunnelState::Connected { .. })
        )
    }

    /// `true` while a Tunnel is connecting, connected or disconnecting.
    fn busy(&self) -> bool {
        self.tunnel_up() || matches!(self.state(), Some(TunnelState::Disconnecting {}))
    }

    /// The active Profile id, by the state's id only.
    fn active(&self) -> Option<ProfileId> {
        match self.state()? {
            TunnelState::Connecting { profile_id } | TunnelState::Connected { profile_id, .. } => {
                Some(*profile_id)
            }
            TunnelState::Disconnecting {} => self.last_active,
            TunnelState::Idle {} | TunnelState::Exited { .. } => None,
        }
    }

    fn name(&self, id: ProfileId) -> Option<&str> {
        self.profiles
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.name.as_str())
    }

    /// `true` once the tray item should exist: the Helper answered, or `TRAY_DEADLINE` passed.
    #[must_use]
    pub fn tray_due(&self, now: Instant) -> bool {
        self.link != Link::Starting || now >= self.started_at + TRAY_DEADLINE
    }

    /// A Tunnel state from the `Subscribe` stream.
    pub fn on_state(&mut self, state: TunnelState, now: Instant, wall_now: u64) -> Vec<Effect> {
        let was_connecting = matches!(self.state(), Some(TunnelState::Connecting { .. }));
        match &state {
            TunnelState::Connecting { profile_id } => {
                self.last_active = Some(*profile_id);
                self.last_error = None;
                if !was_connecting {
                    self.anim_start = Some(now);
                }
            }
            TunnelState::Connected {
                profile_id, since, ..
            } => {
                self.last_active = Some(*profile_id);
                self.last_error = None;
                if self.anchor.map(|(id, s, _)| (id, s)) != Some((*profile_id, *since)) {
                    self.anchor = Some((*profile_id, *since, anchor(now, wall_now, *since)));
                }
            }
            TunnelState::Disconnecting {} => self.last_error = None,
            TunnelState::Exited { reason, .. } => self.last_error = Some(reason.clone()),
            TunnelState::Idle {} => {}
        }
        if !matches!(state, TunnelState::Connected { .. }) {
            self.anchor = None;
        }
        if !matches!(state, TunnelState::Connecting { .. }) {
            self.anim_start = None;
        }
        self.notice = None;
        self.pending = None;
        let ended = matches!(state, TunnelState::Idle {} | TunnelState::Exited { .. });
        self.link = Link::Up(state);
        if self.quitting.is_some() && ended {
            return vec![Effect::Exit(0)];
        }
        Vec::new()
    }

    /// The Helper could not be reached (or the stream failed).
    pub fn on_helper_down(&mut self) {
        self.link = Link::Down;
        self.pending = None;
        self.anchor = None;
        self.anim_start = None;
    }

    /// A menu click, checked against the current view.
    pub fn on_click(&mut self, id: MenuId, now: Instant) -> Vec<Effect> {
        if self.quitting.is_some() {
            return Vec::new();
        }
        let enabled = self.view(now).item(id).is_some_and(|(e, _, _)| e);
        if !enabled {
            return Vec::new();
        }
        match id {
            MenuId::Profile(p) if self.active() == Some(p) => {
                self.pending = Some(Pending::Disconnect);
                vec![Effect::Disconnect(p)]
            }
            MenuId::Profile(p) => {
                self.pending = Some(Pending::Connect(p));
                self.last_error = None;
                self.notice = None;
                vec![Effect::Connect(p)]
            }
            MenuId::Disconnect => match self.active() {
                Some(a) => {
                    self.pending = Some(Pending::Disconnect);
                    vec![Effect::Disconnect(a)]
                }
                None => Vec::new(),
            },
            MenuId::ViewLogs => vec![Effect::OpenLogs],
            MenuId::Quit if self.tunnel_up() => vec![Effect::AskQuit],
            MenuId::Quit => vec![Effect::Exit(0)],
            MenuId::Status | MenuId::NoProfiles | MenuId::Settings => Vec::new(),
        }
    }

    /// The answer to the Quit question.
    pub fn on_quit_answer(&mut self, choice: QuitChoice, now: Instant) -> Vec<Effect> {
        match choice {
            QuitChoice::DisconnectAndQuit if !self.busy() => vec![Effect::Exit(0)],
            QuitChoice::DisconnectAndQuit => {
                self.quitting = Some(now + QUIT_WAIT);
                match self.active() {
                    Some(a) if self.tunnel_up() => vec![Effect::Disconnect(a)],
                    // Already disconnecting: wait for it.
                    _ => Vec::new(),
                }
            }
            QuitChoice::KeepRunning => vec![Effect::Exit(0)],
            QuitChoice::Cancel => Vec::new(),
        }
    }

    /// How the user Connect ended.
    pub fn on_connect_outcome(&mut self, outcome: ConnectOutcome) {
        match outcome {
            ConnectOutcome::Sent => {}
            ConnectOutcome::AlreadyConnected | ConnectOutcome::Failed => self.pending = None,
            ConnectOutcome::Notice(n) => {
                self.pending = None;
                self.notice = Some(n);
            }
        }
    }

    /// The Disconnect command returned (whatever its reply).
    pub fn on_disconnect_done(&mut self) {
        if self.pending == Some(Pending::Disconnect) {
            self.pending = None;
        }
    }

    /// Time passed: the Quit wait ends at its deadline.
    pub fn on_tick(&mut self, now: Instant) -> Vec<Effect> {
        match self.quitting {
            Some(deadline) if now >= deadline => {
                self.quitting = None;
                vec![Effect::WarnQuitTimeout, Effect::Exit(0)]
            }
            _ => Vec::new(),
        }
    }

    /// The next time the view or a deadline changes after `now`: the uptime step (while
    /// `Connected`), the animation step (while `Connecting`), the Quit deadline, the tray deadline
    /// (while `Starting`).
    #[must_use]
    pub fn next_deadline(&self, now: Instant) -> Option<Instant> {
        let step = |start: Instant, unit: Duration| {
            let elapsed = now.saturating_duration_since(start);
            let k = u32::try_from(elapsed.as_nanos() / unit.as_nanos()).unwrap_or(u32::MAX);
            start + unit * k.saturating_add(1)
        };
        let uptime = match (self.state(), self.anchor) {
            (Some(TunnelState::Connected { .. }), Some((_, _, at))) => Some(step(at, UPTIME_STEP)),
            _ => None,
        };
        let anim = match (self.state(), self.anim_start) {
            (Some(TunnelState::Connecting { .. }), Some(at)) => Some(step(at, ANIM_STEP)),
            _ => None,
        };
        let tray = (self.link == Link::Starting)
            .then_some(self.started_at + TRAY_DEADLINE)
            .filter(|t| *t > now);
        [uptime, anim, self.quitting, tray]
            .into_iter()
            .flatten()
            .min()
    }

    fn frame(&self, now: Instant) -> AnimFrame {
        let elapsed = self
            .anim_start
            .map_or(Duration::ZERO, |at| now.saturating_duration_since(at));
        if (elapsed.as_nanos() / ANIM_STEP.as_nanos()).is_multiple_of(2) {
            AnimFrame::A
        } else {
            AnimFrame::B
        }
    }

    fn icon_and_status(&self, now: Instant) -> (IconKind, String) {
        let state = match &self.link {
            Link::Starting => return (IconKind::Disconnected, "Starting…".to_owned()),
            Link::Down => return (IconKind::Error, "Helper not running".to_owned()),
            Link::Up(s) => s,
        };
        match state {
            TunnelState::Connecting { profile_id } => (
                IconKind::Connecting,
                self.name(*profile_id).map_or_else(
                    || "Connecting (unknown Profile)…".to_owned(),
                    |n| format!("Connecting to {n}…"),
                ),
            ),
            TunnelState::Connected { profile_id, ip, .. } => {
                let status = match self.name(*profile_id) {
                    None => "Connected (unknown Profile)".to_owned(),
                    Some(n) => {
                        let up = self.anchor.map_or(Duration::ZERO, |(_, _, at)| {
                            now.saturating_duration_since(at)
                        });
                        format!("{n} · {ip} · {}", uptime_text(up))
                    }
                };
                (IconKind::Connected, status)
            }
            TunnelState::Disconnecting {} => (IconKind::Disconnected, "Disconnecting…".to_owned()),
            TunnelState::Idle {} | TunnelState::Exited { .. } => {
                if let Some(n) = self.notice {
                    let name = match n {
                        Notice::NoSavedPassword(id) => self.name(id).unwrap_or("unknown Profile"),
                        _ => "",
                    };
                    let icon = if n.is_error() {
                        IconKind::Error
                    } else {
                        IconKind::Disconnected
                    };
                    (icon, n.text(name))
                } else if let Some(reason) = &self.last_error {
                    (IconKind::Error, format!("Error: {}", reason_text(reason)))
                } else {
                    (IconKind::Disconnected, "Disconnected".to_owned())
                }
            }
        }
    }

    /// What the tray renders at `now`.
    #[must_use]
    pub fn view(&self, now: Instant) -> View {
        let (icon, status) = self.icon_and_status(now);
        let frame = if icon == IconKind::Connecting {
            self.frame(now)
        } else {
            AnimFrame::A
        };
        let mut items = vec![
            ItemSpec::item(MenuId::Status, status.clone(), false, false),
            ItemSpec::Separator,
        ];
        let active = self.active();
        let frozen = matches!(self.link, Link::Starting | Link::Down)
            || self.pending.is_some()
            || self.quitting.is_some();
        if self.profiles.is_empty() {
            let label = if self.unreadable {
                PROFILES_UNREADABLE
            } else {
                NO_PROFILES
            };
            items.push(ItemSpec::item(MenuId::NoProfiles, label, false, false));
        }
        for p in &self.profiles {
            let is_active = active == Some(p.id) && self.busy();
            let label = if is_active {
                format!("Disconnect {}", p.name.as_str())
            } else {
                p.name.as_str().to_owned()
            };
            let enabled = !frozen && (if self.busy() { is_active } else { true });
            items.push(ItemSpec::item(
                MenuId::Profile(p.id),
                label,
                enabled,
                is_active,
            ));
        }
        if self.busy() && active.is_some_and(|a| self.name(a).is_none()) {
            items.push(ItemSpec::item(
                MenuId::Disconnect,
                "Disconnect",
                !frozen,
                false,
            ));
        }
        items.extend([
            ItemSpec::Separator,
            ItemSpec::item(MenuId::Settings, "Settings…", false, false),
            ItemSpec::item(MenuId::ViewLogs, "View logs", true, false),
            ItemSpec::item(MenuId::Quit, "Quit", true, false),
        ]);
        View {
            icon,
            frame,
            status,
            items,
        }
    }
}
