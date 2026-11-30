//! The notifications (task 015): when the Agent tells the user about a Connection state change,
//! with what text, and whether it may post at all. No OS call and no clock; the macOS adapter of
//! [`Notifier`] lives in the Agent's `platform/notifications`.
//!
//! The rule ([`Watch::step`]) runs once per Reconnect policy step, in the Agent's policy driver,
//! from the [`Input`] the driver fed the policy and the policy state before and after the step.
//! `run(s)` is `true` for the states `Waiting`, `Attempting`, `Suspended`, `Resuming` and
//! `Offline`. Table R (first matching row; every other step gives no event):
//!
//! | row | input | before | after | other | event |
//! | --- | --- | --- | --- | --- | --- |
//! | R1 | `State(Exited{p, was_connected: true})` | not `run` | `run` | — | `Lost{p}` |
//! | R2 | any | — | `GaveUp{reason}` | `before ≠ after`; `p` = the Profile of `before`, else of the input state; no `p` → none | `SignInNeeded{p}` for `reason` = `SignInNeeded` (task 020), else `Failed{p}` with `reason.text()` |
//! | R3 | `State(Connected{p, ip})` | `run` for `p` | not `run` | — | `Reconnected{p, ip}` |
//! | R4 | `State(Connected{p, ip})` | not `run` | — | the user connect is bound to `p` | `Connected{p, ip}` |
//! | R5 | `State(Exited{p, r, was_connected: false})` | not `run` | not `GaveUp` | the user connect is bound to `p` | `Failed{p}` with [`reason_text`] of `r` |
//!
//! Who caused a connect (table W, applied after table R in the same step; closed): `UserConnect`
//! arms the rule and unbinds; `State(Connecting{p})` or `State(AwaitingOtp{p})` (task 018) while armed and not `run(before)` binds `p`
//! and disarms; `State(Connecting{q})` or `State(AwaitingOtp{q})` with another Profile bound unbinds; a `Connected`,
//! `Exited`, `Idle`, `Disconnecting` or `Suspended` state unbinds; `UserDisconnect` and `Quit`
//! disarm and unbind; every other input changes nothing. [`Watch::disarm`] (a user Connect that
//! ended without a Tunnel) disarms and unbinds.
//!
//! A user Connect that ends before a Tunnel starts is classified by [`refused_connect`] (table C)
//! on the main thread, where its outcome arrives.
//!
//! The text (table T; [`Notice::render`] is the only constructor of a [`Notice`]):
//!
//! | event | title | body |
//! | --- | --- | --- |
//! | `Connected{p, ip}` | `Connected to <name>` | `<ip>` |
//! | `Lost{p}` | `Connection to <name> lost — reconnecting` | empty |
//! | `Reconnected{p, ip}` | `Reconnected to <name>` | `<ip>` |
//! | `Failed{p, text}` | `Couldn't connect to <name>: <text>` | empty |
//! | `CodeNeeded{p}` | `Code needed for <name>` | empty |
//! | `SignInNeeded{p}` | `Sign in again to <name>` | empty |
//!
//! Tables R and W never give `CodeNeeded`: its one builder is the Agent's controller, on the
//! Helper's `OtpRequested` for `p` while the Agent is not the active app (task 018).
//!
//! `<text>` is a `&'static str`, so it is never built from a Helper event or a Profile field at
//! run time; its two builders, [`Watch::step`] and [`refused_connect`] (used by the Agent's
//! controller), take it from [`GiveUpReason::text`](crate::reconnect::GiveUpReason::text),
//! [`reason_text`], [`Notice::reason`](crate::ui_model::Notice::reason) or [`HELPER_DOWN_TEXT`].
//! The other inputs of [`Notice::render`] are the Profile id, an `IpAddr` and the Profile's
//! [`ProfileName`]; so the username, server, secrets and pin of a Profile or a state are not
//! inputs of a notice (test `planted_values_never_in_text`). The identifier and thread id of a
//! notice are its Profile id: a newer notice of a Profile replaces the older one.
//!
//! The authorization gate (table G, [`Gate`]; an exhaustive `match`, no catch-all arm):
//!
//! | state | input | next | effects |
//! | --- | --- | --- | --- |
//! | `Unasked` | notice `n` | `Asking{n}` | `RequestAuth` |
//! | `Asking{_}` | notice `n` | `Asking{n}` (the newer replaces the queued one) | — |
//! | `Asking{n}` | answer `Granted` | `Granted` | `Post(n)` |
//! | `Asking{_}` | answer `Denied` / `Unavailable` / `Error` | `Off` | `LogOff(answer)` |
//! | `Granted` | notice `n` | `Granted` | `Post(n)` |
//! | `Off` | notice | `Off` | — |
//! | `Unasked`, `Granted`, `Off` | answer | unchanged | — |

#[cfg(test)]
mod tests;

use std::fmt;
use std::net::IpAddr;

use crate::ipc::TunnelState;
use crate::profile::{ProfileId, ProfileName};
use crate::reconnect::{Input, State};
use crate::ui_model::{ConnectOutcome, HELPER_DOWN_TEXT, reason_text};

/// The kind of a notice (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    /// A user connect reached `Connected`.
    Connected,
    /// A drop started the Reconnect policy.
    Lost,
    /// The Reconnect policy reached `Connected` again.
    Reconnected,
    /// The policy gave up, or a user connect failed.
    Failed,
    /// The gateway asks for a one-time code (task 018).
    CodeNeeded,
    /// The policy gave up on an SSO Profile: the user must sign in again (task 020).
    SignInNeeded,
}

impl NoticeKind {
    /// The kind, for logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Connected => "connected",
            Self::Lost => "lost",
            Self::Reconnected => "reconnected",
            Self::Failed => "failed",
            Self::CodeNeeded => "code_needed",
            Self::SignInNeeded => "sign_in_needed",
        }
    }
}

/// What the rule decided to tell (closed list). `Debug` prints the kind and the Profile id only.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// A user connect of `profile_id` reached `Connected` with `ip`.
    Connected {
        /// The Profile.
        profile_id: ProfileId,
        /// The assigned address.
        ip: IpAddr,
    },
    /// A drop of `profile_id` started the Reconnect policy.
    Lost {
        /// The Profile.
        profile_id: ProfileId,
    },
    /// The Reconnect policy of `profile_id` reached `Connected` with `ip`.
    Reconnected {
        /// The Profile.
        profile_id: ProfileId,
        /// The assigned address.
        ip: IpAddr,
    },
    /// The policy gave up on `profile_id`, or its user connect failed.
    Failed {
        /// The Profile.
        profile_id: ProfileId,
        /// The reason's kind, for logs.
        reason: &'static str,
        /// The reason text (closed tables only).
        text: &'static str,
    },
    /// The gateway asks `profile_id` for a one-time code (task 018).
    CodeNeeded {
        /// The Profile.
        profile_id: ProfileId,
    },
    /// The policy gave up on SSO Profile `profile_id` for want of a Session cookie (task 020).
    SignInNeeded {
        /// The Profile.
        profile_id: ProfileId,
    },
}

impl Event {
    /// The Profile.
    #[must_use]
    pub const fn profile_id(&self) -> ProfileId {
        match self {
            Self::Connected { profile_id, .. }
            | Self::Lost { profile_id }
            | Self::Reconnected { profile_id, .. }
            | Self::Failed { profile_id, .. }
            | Self::CodeNeeded { profile_id }
            | Self::SignInNeeded { profile_id } => *profile_id,
        }
    }

    /// The kind.
    #[must_use]
    pub const fn kind(&self) -> NoticeKind {
        match self {
            Self::Connected { .. } => NoticeKind::Connected,
            Self::Lost { .. } => NoticeKind::Lost,
            Self::Reconnected { .. } => NoticeKind::Reconnected,
            Self::Failed { .. } => NoticeKind::Failed,
            Self::CodeNeeded { .. } => NoticeKind::CodeNeeded,
            Self::SignInNeeded { .. } => NoticeKind::SignInNeeded,
        }
    }
}

impl fmt::Debug for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Event")
            .field("kind", &self.kind().kind())
            .field("profile_id", &self.profile_id())
            .finish_non_exhaustive()
    }
}

/// `true` while the policy runs for a Profile.
const fn run(s: &State) -> bool {
    matches!(
        s,
        State::Waiting { .. }
            | State::Attempting { .. }
            | State::Suspended { .. }
            | State::Resuming { .. }
            | State::Offline { .. }
    )
}

/// The Profile a running policy is for.
const fn run_profile(s: &State) -> Option<ProfileId> {
    match s {
        State::Waiting { profile_id, .. }
        | State::Attempting { profile_id, .. }
        | State::Suspended { profile_id }
        | State::Resuming { profile_id }
        | State::Offline { profile_id, .. } => Some(*profile_id),
        State::Idle | State::GaveUp { .. } => None,
    }
}

/// The Profile a Tunnel state names, if any.
const fn state_profile(state: &TunnelState) -> Option<ProfileId> {
    match state {
        TunnelState::Connecting { profile_id }
        | TunnelState::AwaitingOtp { profile_id }
        | TunnelState::Connected { profile_id, .. }
        | TunnelState::Exited { profile_id, .. }
        | TunnelState::Suspended { profile_id, .. } => Some(*profile_id),
        TunnelState::Idle {} | TunnelState::Disconnecting {} => None,
    }
}

/// The rule's memory: who caused the connect in progress (table W in the module docs).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Watch {
    armed: bool,
    user: Option<ProfileId>,
}

impl Watch {
    /// Nothing armed, nothing bound.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            armed: false,
            user: None,
        }
    }

    /// One policy step: the event table R gives for `input` with the policy at `before` and then
    /// `after`, then table W's update (module docs).
    pub fn step(&mut self, input: Input<'_>, before: &State, after: &State) -> Option<Event> {
        let state = match input {
            Input::State { state, .. } => Some(state),
            _ => None,
        };
        let event = self.rule(state, before, after);
        self.remember(input, before);
        event
    }

    /// A user Connect ended without starting a Tunnel (its outcome was not `Sent`): nothing is
    /// armed or bound any more.
    pub const fn disarm(&mut self) {
        self.armed = false;
        self.user = None;
    }

    fn rule(&self, state: Option<&TunnelState>, before: &State, after: &State) -> Option<Event> {
        // R1
        if let Some(TunnelState::Exited {
            profile_id,
            was_connected: true,
            ..
        }) = state
            && !run(before)
            && run(after)
        {
            return Some(Event::Lost {
                profile_id: *profile_id,
            });
        }
        // R2
        if let State::GaveUp { reason, .. } = after
            && before != after
        {
            let profile_id = run_profile(before).or_else(|| state.and_then(state_profile))?;
            if *reason == crate::reconnect::GiveUpReason::SignInNeeded {
                return Some(Event::SignInNeeded { profile_id });
            }
            return Some(Event::Failed {
                profile_id,
                reason: reason.kind(),
                text: reason.text(),
            });
        }
        match state {
            // R3, R4
            Some(TunnelState::Connected { profile_id, ip, .. }) => {
                if run(before) && run_profile(before) == Some(*profile_id) && !run(after) {
                    Some(Event::Reconnected {
                        profile_id: *profile_id,
                        ip: *ip,
                    })
                } else if !run(before) && self.user == Some(*profile_id) {
                    Some(Event::Connected {
                        profile_id: *profile_id,
                        ip: *ip,
                    })
                } else {
                    None
                }
            }
            // R5
            Some(TunnelState::Exited {
                profile_id,
                reason,
                was_connected: false,
                ..
            }) if !run(before)
                && !matches!(after, State::GaveUp { .. })
                && self.user == Some(*profile_id) =>
            {
                Some(Event::Failed {
                    profile_id: *profile_id,
                    reason: reason.kind(),
                    text: reason_text(reason),
                })
            }
            _ => None,
        }
    }

    fn remember(&mut self, input: Input<'_>, before: &State) {
        match input {
            Input::UserConnect => {
                self.armed = true;
                self.user = None;
            }
            Input::UserDisconnect | Input::Quit => self.disarm(),
            Input::State { state, .. } => match state {
                TunnelState::Connecting { profile_id }
                | TunnelState::AwaitingOtp { profile_id } => {
                    if self.armed && !run(before) {
                        self.user = Some(*profile_id);
                        self.armed = false;
                    } else if self.user.is_some_and(|u| u != *profile_id) {
                        self.user = None;
                    }
                }
                TunnelState::Connected { .. }
                | TunnelState::Exited { .. }
                | TunnelState::Idle {}
                | TunnelState::Disconnecting {}
                | TunnelState::Suspended { .. } => self.user = None,
            },
            Input::Cancel
            | Input::Tick
            | Input::ProfileGone(_)
            | Input::Sleep
            | Input::Wake
            | Input::NetworkChanged
            | Input::NetworkLost
            | Input::NetworkBack
            | Input::OtpCancelled
            | Input::TrustedNetwork { .. }
            | Input::Outcome { .. } => {}
        }
    }
}

/// Table C: the `Couldn't connect` reason of a user Connect that ended before a Tunnel started,
/// as `(kind, text)`; `None` for the outcomes that post nothing (`Sent`: the Tunnel states
/// decide; `AlreadyConnected`; `NoPassword`: the password prompt opens; `AwaitingTrust`: the
/// trust window asks; `SignInCancelled`: the user cancelled the sign-in, task 020). Every `Notice`
/// gives its [`Notice::reason`](crate::ui_model::Notice::reason);
/// `Failed` gives [`HELPER_DOWN_TEXT`].
#[must_use]
pub const fn refused_connect(outcome: ConnectOutcome) -> Option<(&'static str, &'static str)> {
    match outcome {
        ConnectOutcome::Sent
        | ConnectOutcome::AlreadyConnected
        | ConnectOutcome::NoPassword
        | ConnectOutcome::AwaitingTrust
        | ConnectOutcome::SignInCancelled => None,
        ConnectOutcome::Notice(n) => Some((n.kind(), n.reason())),
        ConnectOutcome::Failed => Some(("helper_unreachable", HELPER_DOWN_TEXT)),
    }
}

/// A notice as posted: the fixed text of table T. Its fields are private; [`Notice::render`] is
/// its only constructor. `Debug` prints the kind and the Profile id only.
#[derive(Clone, PartialEq, Eq)]
pub struct Notice {
    profile_id: ProfileId,
    kind: NoticeKind,
    title: String,
    body: String,
}

impl Notice {
    /// The notice of `event` for the Profile named `name` (table T).
    #[must_use]
    pub fn render(event: &Event, name: &ProfileName) -> Self {
        let name = name.as_str();
        let (title, body) = match event {
            Event::Connected { ip, .. } => (format!("Connected to {name}"), ip.to_string()),
            Event::Lost { .. } => (
                format!("Connection to {name} lost — reconnecting"),
                String::new(),
            ),
            Event::Reconnected { ip, .. } => (format!("Reconnected to {name}"), ip.to_string()),
            Event::Failed { text, .. } => {
                (format!("Couldn't connect to {name}: {text}"), String::new())
            }
            Event::CodeNeeded { .. } => (format!("Code needed for {name}"), String::new()),
            Event::SignInNeeded { .. } => (format!("Sign in again to {name}"), String::new()),
        };
        Self {
            profile_id: event.profile_id(),
            kind: event.kind(),
            title,
            body,
        }
    }

    /// The Profile.
    #[must_use]
    pub const fn profile_id(&self) -> ProfileId {
        self.profile_id
    }

    /// The kind.
    #[must_use]
    pub const fn kind(&self) -> NoticeKind {
        self.kind
    }

    /// The title.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    /// The body (empty for `lost`, `Couldn't connect`, `Code needed` and `Sign in again`).
    #[must_use]
    pub fn body(&self) -> &str {
        &self.body
    }

    /// The request identifier: the Profile id, so a newer notice replaces the older one.
    #[must_use]
    pub fn identifier(&self) -> String {
        self.profile_id.to_string()
    }

    /// The thread id: the Profile id.
    #[must_use]
    pub fn thread_id(&self) -> String {
        self.profile_id.to_string()
    }
}

impl fmt::Debug for Notice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Notice")
            .field("kind", &self.kind.kind())
            .field("profile_id", &self.profile_id)
            .finish_non_exhaustive()
    }
}

/// The answer to the authorization request (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthAnswer {
    /// The user allowed notifications.
    Granted,
    /// The user (or an earlier choice) refused them.
    Denied,
    /// The notification center is not available (no bundle).
    Unavailable,
    /// The request failed.
    Error,
}

impl AuthAnswer {
    /// The kind, for logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Granted => "granted",
            Self::Denied => "denied",
            Self::Unavailable => "unavailable",
            Self::Error => "error",
        }
    }
}

/// What the gate asks the controller to do (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateEffect {
    /// Ask for permission (once per run).
    RequestAuth,
    /// Post this notice.
    Post(Notice),
    /// Log once that notifications are off, with this answer.
    LogOff(AuthAnswer),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum GateState {
    Unasked,
    Asking(Notice),
    Granted,
    Off,
}

/// The authorization gate (table G in the module docs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gate {
    state: GateState,
}

impl Default for Gate {
    fn default() -> Self {
        Self::new()
    }
}

impl Gate {
    /// Not asked yet.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            state: GateState::Unasked,
        }
    }

    /// A notice is due.
    pub fn on_notice(&mut self, notice: Notice) -> Vec<GateEffect> {
        match &self.state {
            GateState::Unasked => {
                self.state = GateState::Asking(notice);
                vec![GateEffect::RequestAuth]
            }
            GateState::Asking(_) => {
                self.state = GateState::Asking(notice);
                Vec::new()
            }
            GateState::Granted => vec![GateEffect::Post(notice)],
            GateState::Off => Vec::new(),
        }
    }

    /// The authorization answer arrived.
    pub fn on_answer(&mut self, answer: AuthAnswer) -> Vec<GateEffect> {
        let state = std::mem::replace(&mut self.state, GateState::Off);
        match (state, answer) {
            (GateState::Asking(n), AuthAnswer::Granted) => {
                self.state = GateState::Granted;
                vec![GateEffect::Post(n)]
            }
            (
                GateState::Asking(_),
                a @ (AuthAnswer::Denied | AuthAnswer::Unavailable | AuthAnswer::Error),
            ) => {
                self.state = GateState::Off;
                vec![GateEffect::LogOff(a)]
            }
            (s @ (GateState::Unasked | GateState::Granted | GateState::Off), _) => {
                self.state = s;
                Vec::new()
            }
        }
    }
}

/// The notification port (the macOS adapter is the Agent's `MacNotifier`; tests use fakes).
/// Called on the main thread; neither method waits.
pub trait Notifier {
    /// Asks for permission to show alerts with sound; `answer` is called once, later, on any
    /// thread (or at once when the answer is known without asking).
    fn request_authorization(&self, answer: Box<dyn FnOnce(AuthAnswer) + Send>);
    /// Posts `notice` with its identifier and thread id.
    fn post(&self, notice: &Notice);
}
