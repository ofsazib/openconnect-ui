//! The session tracker (task 027): a pure state machine on the Agent's main thread that turns
//! Tunnel states, Reconnect policy answers and user steps into one [`SessionRecord`] per session
//! and asks for counter reads while a session is open. No I/O and no clock of its own: every
//! input takes the monotonic `now` and the wall time `wall` (Unix seconds).
//!
//! States (closed): `None`; `Open { user_disconnect }`; `Closing { cause: User | Other }`;
//! `AwaitDecision { drop = (p, at), user_ended }`; `RunPending`. Every state but `None` holds the
//! session: its Profile, `started_at` (the first `Connected`'s `since`), its monotonic anchor
//! (`ui_model::anchor`), the assigned IP, its [`Counter`] and the read in flight. A record's
//! `ended_at` is `started_at` plus the monotonic time from the anchor to the instant the session
//! left `Connected` (the first `Disconnecting`, `Exited`, … that ended it, or the `Quit`).
//!
//! What the Helper publishes after `Disconnecting` (its Tunnel machine, `crate::tunnel`): a
//! `Disconnect` teardown ends `Idle`; a `Suspend` teardown ends `Suspended` (a `Disconnect` that
//! joins it ends `Idle`); a Helper-side teardown ends `Exited`. The tracker keeps who started the
//! teardown: `User(Disconnect)` while `Open` sets `user_disconnect`, and `Disconnecting` carries it
//! into `Closing(User)`; any other `Disconnecting` is `Closing(Other)`.
//!
//! Transitions (closed; every pair not listed changes nothing):
//!
//! | state | input | next | effects |
//! | --- | --- | --- | --- |
//! | `None` | `Connected{p}` | `Open` (new; counted from the interface's start when it is the first state since start) | `Read` |
//! | `Open{p}` | `Connected{p}` | `Open` (`started_at` and anchor kept from the first; the IP is the new one, which the next read asks) | — |
//! | `Open{p, user_disconnect}` | `Connected{q ≠ p}` | `Open` (new) | `Write(Disconnected)` if `user_disconnect` else `Write(Dropped)`; `Read` |
//! | `Open` | `User(Disconnect)` | `Open`, `user_disconnect = true` | — |
//! | `Open{user_disconnect}` | `Disconnecting` | `Closing(User)` if `user_disconnect` else `Closing(Other)` | — |
//! | `Open`, `Closing` | `Idle` | `None` | `Write(Disconnected)` |
//! | `Open`, `Closing` | `Suspended` | `None` | `Write(Suspended)` |
//! | `Open{user_disconnect = true}`, `Closing(User)` | `Exited`, `Connecting`, `AwaitingOtp` | `None` | `Write(Disconnected)` |
//! | `Closing(User)` | `Connected` | `Open` (new) | `Write(Disconnected)`, `Read` |
//! | `Open{user_disconnect = false}`, `Closing(Other)` | `Exited{p, at, was_connected: true}` | `AwaitDecision((p, at))` | — |
//! | `Open{user_disconnect = false}`, `Closing(Other)` | `Exited{was_connected: false}`, `Connecting`, `AwaitingOtp` | `None` | `Write(Dropped)` |
//! | `Closing(Other)` | `Connected` | `Open` (new) | `Write(Dropped)`, `Read` |
//! | `AwaitDecision(d)` | `DropDecision(d, None)` | `None` | `Write(Dropped)` |
//! | `AwaitDecision(d)` | `DropDecision(d, GaveUp{r})` | `None` | `Write(GaveUp(r))` |
//! | `AwaitDecision(d, user_ended = false)` | `DropDecision(d, Waiting / Attempting / Suspended / Offline)` | `RunPending` | — |
//! | `AwaitDecision(d, user_ended = true)` | `DropDecision(d, Waiting / Attempting / Suspended / Offline)` | `None` | `Write(Dropped)` |
//! | `AwaitDecision` | `User(_)` | same, `user_ended = true` | — |
//! | `RunPending` | `User(_)` | `None` | `Write(Dropped)` |
//! | `AwaitDecision{p, user_ended = false}`, `RunPending{p}` | `Connected{p}` | `Open` (new) | `Write(Reconnected)`, `Read` |
//! | `AwaitDecision{p, user_ended = true}` | `Connected{p}` | `Open` (new) | `Write(Dropped)`, `Read` |
//! | `AwaitDecision{p}`, `RunPending{p}` | `Connected{q ≠ p}` | `Open` (new) | `Write(Dropped)`, `Read` |
//! | `RunPending` | `View(GaveUp{r})` | `None` | `Write(GaveUp(r))` |
//! | `RunPending` | `View(None)` | `None` | `Write(Dropped)` |
//! | `Open{user_disconnect = false}`, `Closing(Other)` | `Quit` | `None` | `Write(AgentQuit)` |
//! | `Open{user_disconnect = true}`, `Closing(User)` | `Quit` | `None` | `Write(Disconnected)` |
//! | `AwaitDecision`, `RunPending` | `Quit` | `None` | `Write(Dropped)` |
//! | `Open`, no read in flight | `Tick`, `now ≥` the last read's start + [`POLL_STEP`] | same | `Read` |
//! | any with a session | `Sample(token)`, `token` = its read in flight | same; the counter takes the reading | — |
//!
//! A `Sample` with any other token, or with no session, is refused (nothing changes). `Quit` in
//! `None` changes nothing, so a second `Quit` writes nothing. Each transition logs one debug
//! `history_session` line with the state kinds, the Profile id and the end kind only.

use std::fmt;
use std::net::IpAddr;
use std::time::Instant;

use super::{EndKind, GiveUpKind, SessionRecord};
use crate::ipc::TunnelState;
use crate::profile::ProfileId;
use crate::reconnect::ReconnectView;
use crate::traffic::{Counter, CounterLine, IfSample, POLL_STEP, Totals};
use crate::ui_model::anchor;

/// A user step that ends a pending Reconnect policy run (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserStep {
    /// A user Connect.
    Connect,
    /// A user Disconnect.
    Disconnect,
    /// `Cancel reconnect`.
    Cancel,
}

/// Who started a teardown (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeardownCause {
    /// A user Disconnect.
    User,
    /// Anything else (sleep, a Helper-side teardown, a Disconnect not from the user).
    Other,
}

/// The id of one counter read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadToken(u64);

/// A counter read for the open session. `Debug` hides the IP.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ReadRequest {
    /// Its id.
    pub token: ReadToken,
    /// The assigned IP whose interface is read.
    pub ip: IpAddr,
}

impl fmt::Debug for ReadRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReadRequest")
            .field("token", &self.token)
            .finish_non_exhaustive()
    }
}

/// What the tracker asks the Agent to do (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackerEffect {
    /// Append this record to the history file.
    Write(SessionRecord),
    /// Read the counters of the interface holding this IP.
    Read(ReadRequest),
}

#[derive(Debug, Clone)]
struct Session {
    profile_id: ProfileId,
    started_at: u64,
    anchor: Instant,
    ip: IpAddr,
    counter: Counter,
    in_flight: Option<(ReadToken, Instant)>,
    last_read: Option<Instant>,
    found: bool,
}

#[derive(Debug, Clone)]
enum State {
    None,
    Open {
        s: Session,
        user_disconnect: bool,
    },
    Closing {
        s: Session,
        ended: Instant,
        cause: TeardownCause,
    },
    AwaitDecision {
        s: Session,
        ended: Instant,
        drop: (ProfileId, u64),
        user_ended: bool,
    },
    RunPending {
        s: Session,
        ended: Instant,
    },
}

impl State {
    const fn kind(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Open { .. } => "open",
            Self::Closing { .. } => "closing",
            Self::AwaitDecision { .. } => "await_decision",
            Self::RunPending { .. } => "run_pending",
        }
    }

    const fn session(&self) -> Option<&Session> {
        match self {
            Self::None => None,
            Self::Open { s, .. }
            | Self::Closing { s, .. }
            | Self::AwaitDecision { s, .. }
            | Self::RunPending { s, .. } => Some(s),
        }
    }

    const fn session_mut(&mut self) -> Option<&mut Session> {
        match self {
            Self::None => None,
            Self::Open { s, .. }
            | Self::Closing { s, .. }
            | Self::AwaitDecision { s, .. }
            | Self::RunPending { s, .. } => Some(s),
        }
    }
}

/// The session tracker. See the module docs.
#[derive(Debug, Clone)]
pub struct Tracker {
    state: State,
    next_token: u64,
}

impl Default for Tracker {
    fn default() -> Self {
        Self::new()
    }
}

impl Tracker {
    /// No session.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            state: State::None,
            next_token: 0,
        }
    }

    /// A Tunnel state; `first` for the first since the Agent started.
    pub fn on_state(
        &mut self,
        state: &TunnelState,
        first: bool,
        now: Instant,
        wall: u64,
    ) -> Vec<TrackerEffect> {
        let before = self.state.kind();
        let mut fx = Vec::new();
        let old = std::mem::replace(&mut self.state, State::None);
        // A session ending, with its record's end instant and kind; `Some(next)` keeps a state.
        let (next, ended) = match old {
            State::None => (None, None),
            State::Open { s, user_disconnect } => Self::from_open(s, user_disconnect, state, now),
            State::Closing { s, ended, cause } => Self::from_closing(s, ended, cause, state),
            State::AwaitDecision {
                s,
                ended,
                user_ended,
                ..
            } if matches!(state, TunnelState::Connected { .. }) => {
                let end = if !user_ended && Some(s.profile_id) == connected_profile(state) {
                    EndKind::Reconnected
                } else {
                    EndKind::Dropped
                };
                (None, Some((s, ended, end)))
            }
            State::RunPending { s, ended } if matches!(state, TunnelState::Connected { .. }) => {
                let end = if Some(s.profile_id) == connected_profile(state) {
                    EndKind::Reconnected
                } else {
                    EndKind::Dropped
                };
                (None, Some((s, ended, end)))
            }
            old @ (State::AwaitDecision { .. } | State::RunPending { .. }) => (Some(old), None),
        };
        let had_session = ended.is_some();
        if let Some((s, at, end)) = ended {
            fx.push(write(&s, at, end));
        }
        self.state = match next {
            Some(kept) => kept,
            None => match state {
                // A `Connected` that is not the open session's opens a new one; it counts from
                // the interface's start only as the first state since start.
                TunnelState::Connected {
                    profile_id,
                    ip,
                    since,
                } => self.open(
                    *profile_id,
                    *ip,
                    *since,
                    first && !had_session,
                    now,
                    wall,
                    &mut fx,
                ),
                _ => State::None,
            },
        };
        self.log(before, &fx);
        fx
    }

    /// An `Open` session and a state: `(Some(next), None)` keeps a session, `(None, ended)`
    /// ends it (module table).
    fn from_open(
        mut s: Session,
        user_disconnect: bool,
        state: &TunnelState,
        now: Instant,
    ) -> (Option<State>, Option<(Session, Instant, EndKind)>) {
        let user_end = if user_disconnect {
            EndKind::Disconnected
        } else {
            EndKind::Dropped
        };
        match state {
            TunnelState::Connected { profile_id, ip, .. } if *profile_id == s.profile_id => {
                s.ip = *ip;
                (Some(State::Open { s, user_disconnect }), None)
            }
            TunnelState::Disconnecting {} => {
                let cause = if user_disconnect {
                    TeardownCause::User
                } else {
                    TeardownCause::Other
                };
                (
                    Some(State::Closing {
                        s,
                        ended: now,
                        cause,
                    }),
                    None,
                )
            }
            TunnelState::Idle {} => (None, Some((s, now, EndKind::Disconnected))),
            TunnelState::Suspended { .. } => (None, Some((s, now, EndKind::Suspended))),
            TunnelState::Exited {
                profile_id,
                at,
                was_connected: true,
                ..
            } if !user_disconnect => (
                Some(State::AwaitDecision {
                    s,
                    ended: now,
                    drop: (*profile_id, *at),
                    user_ended: false,
                }),
                None,
            ),
            TunnelState::Connected { .. }
            | TunnelState::Exited { .. }
            | TunnelState::Connecting { .. }
            | TunnelState::AwaitingOtp { .. } => (None, Some((s, now, user_end))),
        }
    }

    /// A `Closing` session and a state (module table).
    fn from_closing(
        s: Session,
        ended: Instant,
        cause: TeardownCause,
        state: &TunnelState,
    ) -> (Option<State>, Option<(Session, Instant, EndKind)>) {
        let end = match (cause, state) {
            (_, TunnelState::Disconnecting {}) => {
                return (Some(State::Closing { s, ended, cause }), None);
            }
            (_, TunnelState::Suspended { .. }) => EndKind::Suspended,
            (_, TunnelState::Idle {}) | (TeardownCause::User, _) => EndKind::Disconnected,
            (
                TeardownCause::Other,
                TunnelState::Exited {
                    profile_id,
                    at,
                    was_connected: true,
                    ..
                },
            ) => {
                return (
                    Some(State::AwaitDecision {
                        s,
                        ended,
                        drop: (*profile_id, *at),
                        user_ended: false,
                    }),
                    None,
                );
            }
            (
                TeardownCause::Other,
                TunnelState::Exited { .. }
                | TunnelState::Connecting { .. }
                | TunnelState::AwaitingOtp { .. }
                | TunnelState::Connected { .. },
            ) => EndKind::Dropped,
        };
        (None, Some((s, ended, end)))
    }

    /// The Reconnect policy driver's answer to the drop `(profile_id, at)`: its view after the
    /// turn that took that drop's `Exited`.
    pub fn on_decision(
        &mut self,
        profile_id: ProfileId,
        at: u64,
        view: Option<ReconnectView>,
    ) -> Vec<TrackerEffect> {
        let before = self.state.kind();
        let mut fx = Vec::new();
        let old = std::mem::replace(&mut self.state, State::None);
        self.state = match old {
            State::AwaitDecision {
                s,
                ended,
                drop,
                user_ended,
            } if drop == (profile_id, at) => match view {
                None => {
                    fx.push(write(&s, ended, EndKind::Dropped));
                    State::None
                }
                Some(ReconnectView::GaveUp { reason, .. }) => {
                    fx.push(write(
                        &s,
                        ended,
                        EndKind::GaveUp {
                            reason: GiveUpKind::from(reason),
                        },
                    ));
                    State::None
                }
                Some(
                    ReconnectView::Waiting { .. }
                    | ReconnectView::Attempting { .. }
                    | ReconnectView::Suspended { .. }
                    | ReconnectView::Offline { .. },
                ) => {
                    if user_ended {
                        fx.push(write(&s, ended, EndKind::Dropped));
                        State::None
                    } else {
                        State::RunPending { s, ended }
                    }
                }
            },
            old => old,
        };
        self.log(before, &fx);
        fx
    }

    /// A Reconnect policy view (sent by the driver when it changed).
    pub fn on_view(&mut self, view: Option<ReconnectView>) -> Vec<TrackerEffect> {
        let before = self.state.kind();
        let mut fx = Vec::new();
        let old = std::mem::replace(&mut self.state, State::None);
        self.state = match (old, view) {
            (State::RunPending { s, ended }, None) => {
                fx.push(write(&s, ended, EndKind::Dropped));
                State::None
            }
            (State::RunPending { s, ended }, Some(ReconnectView::GaveUp { reason, .. })) => {
                fx.push(write(
                    &s,
                    ended,
                    EndKind::GaveUp {
                        reason: GiveUpKind::from(reason),
                    },
                ));
                State::None
            }
            (old, _) => old,
        };
        self.log(before, &fx);
        fx
    }

    /// A user step (sent with the driver's message of the same step).
    pub fn on_user(&mut self, step: UserStep) -> Vec<TrackerEffect> {
        let before = self.state.kind();
        let mut fx = Vec::new();
        let old = std::mem::replace(&mut self.state, State::None);
        self.state = match (old, step) {
            (State::Open { s, .. }, UserStep::Disconnect) => State::Open {
                s,
                user_disconnect: true,
            },
            (State::AwaitDecision { s, ended, drop, .. }, _) => State::AwaitDecision {
                s,
                ended,
                drop,
                user_ended: true,
            },
            (State::RunPending { s, ended }, _) => {
                fx.push(write(&s, ended, EndKind::Dropped));
                State::None
            }
            (old, _) => old,
        };
        self.log(before, &fx);
        fx
    }

    /// The Agent quits.
    pub fn on_quit(&mut self, now: Instant) -> Vec<TrackerEffect> {
        let before = self.state.kind();
        let mut fx = Vec::new();
        match std::mem::replace(&mut self.state, State::None) {
            State::None => {}
            State::Open {
                s,
                user_disconnect: false,
            } => fx.push(write(&s, now, EndKind::AgentQuit)),
            State::Open {
                s,
                user_disconnect: true,
            } => fx.push(write(&s, now, EndKind::Disconnected)),
            State::Closing {
                s,
                ended,
                cause: TeardownCause::Other,
            } => fx.push(write(&s, ended, EndKind::AgentQuit)),
            State::Closing {
                s,
                ended,
                cause: TeardownCause::User,
            } => fx.push(write(&s, ended, EndKind::Disconnected)),
            State::AwaitDecision { s, ended, .. } | State::RunPending { s, ended } => {
                fx.push(write(&s, ended, EndKind::Dropped));
            }
        }
        self.log(before, &fx);
        fx
    }

    /// A tick of the main loop: a `Read` when the open session's poll is due.
    pub fn on_tick(&mut self, now: Instant) -> Vec<TrackerEffect> {
        if self.next_poll().is_some_and(|at| now >= at) {
            let token = self.token();
            if let State::Open { s, .. } = &mut self.state {
                s.in_flight = Some((token, now));
                return vec![TrackerEffect::Read(ReadRequest { token, ip: s.ip })];
            }
        }
        Vec::new()
    }

    /// The reading of read `token` (`None`: no interface found, or the read failed). Any token
    /// other than the session's read in flight is refused.
    pub fn on_sample(&mut self, token: ReadToken, sample: Option<IfSample>) {
        let Some(s) = self.state.session_mut() else {
            return;
        };
        let Some((t, started)) = s.in_flight else {
            return;
        };
        if t != token {
            return;
        }
        s.in_flight = None;
        s.last_read = Some(started);
        s.found = sample.is_some();
        s.counter.observe(sample);
    }

    /// When the next `Read` is due: only in `Open` with no read in flight.
    #[must_use]
    pub fn next_poll(&self) -> Option<Instant> {
        match &self.state {
            State::Open { s, .. } if s.in_flight.is_none() => {
                s.last_read.and_then(|at| at.checked_add(POLL_STEP))
            }
            _ => None,
        }
    }

    /// The menu's counter: `None` without an open session; `Dash` before the first reading
    /// or when the last one found no interface; else the totals.
    #[must_use]
    pub fn traffic(&self) -> Option<CounterLine> {
        match &self.state {
            State::Open { s, .. } if s.found => Some(CounterLine::Totals(s.counter.totals())),
            State::Open { .. } => Some(CounterLine::Dash),
            _ => None,
        }
    }

    /// Whether a session is open (the `Connected` part of its life).
    #[must_use]
    pub const fn is_open(&self) -> bool {
        matches!(self.state, State::Open { .. })
    }

    /// The state's kind, for tests and logs.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        self.state.kind()
    }

    fn token(&mut self) -> ReadToken {
        self.next_token = self.next_token.wrapping_add(1);
        ReadToken(self.next_token)
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "one session's fields, all needed"
    )]
    fn open(
        &mut self,
        profile_id: ProfileId,
        ip: IpAddr,
        since: u64,
        from_zero: bool,
        now: Instant,
        wall: u64,
        fx: &mut Vec<TrackerEffect>,
    ) -> State {
        let token = self.token();
        fx.push(TrackerEffect::Read(ReadRequest { token, ip }));
        State::Open {
            s: Session {
                profile_id,
                started_at: since,
                anchor: anchor(now, wall, since),
                ip,
                counter: Counter::new(from_zero),
                in_flight: Some((token, now)),
                last_read: None,
                found: false,
            },
            user_disconnect: false,
        }
    }

    fn log(&self, before: &'static str, fx: &[TrackerEffect]) {
        let after = self.state.kind();
        let end = fx.iter().find_map(|f| match f {
            TrackerEffect::Write(r) => Some(r),
            TrackerEffect::Read(_) => None,
        });
        if before == after && end.is_none() {
            return;
        }
        if let Some(r) = end {
            tracing::debug!(
                event = "history_session",
                from = before,
                to = after,
                profile_id = %r.profile_id,
                end = r.end.kind()
            );
        } else {
            tracing::debug!(
                event = "history_session",
                from = before,
                to = after,
                profile_id = ?self.state.session().map(|s| s.profile_id.to_string())
            );
        }
    }
}

/// The Profile of a `Connected` state.
const fn connected_profile(state: &TunnelState) -> Option<ProfileId> {
    match state {
        TunnelState::Connected { profile_id, .. } => Some(*profile_id),
        _ => None,
    }
}

/// The record of `s` ended at monotonic `ended` with `end`.
fn write(s: &Session, ended: Instant, end: EndKind) -> TrackerEffect {
    let dur = ended.saturating_duration_since(s.anchor).as_secs();
    let t: Totals = s.counter.totals();
    TrackerEffect::Write(SessionRecord {
        profile_id: s.profile_id,
        started_at: s.started_at,
        ended_at: s.started_at.saturating_add(dur),
        bytes_in: t.bytes_in,
        bytes_out: t.bytes_out,
        end,
    })
}
