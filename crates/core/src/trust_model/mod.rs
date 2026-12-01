//! The Server fingerprint trust flow (task 013): one state value, [`TrustModel`], updated by
//! [`TrustInput`]s, and what the trust window draws ([`TrustView`]). No OS call, no clock, no
//! egui: the controller runs its [`TrustEffect`]s.
//!
//! [`route`] decides a connect: a Profile with a stored pin becomes a [`PinnedProfile`] and
//! connects; one without is probed first.
//!
//! States (closed): `Idle`, `Asking` (the first-use dialog), `Alerting` (the mismatch alert is
//! up), `Details` (the replace view), `Storing` (a `Pin` job is in flight). Transitions (closed;
//! the last row is the only `_` arm and it returns no effect):
//!
//! | state | input | next | effects |
//! | --- | --- | --- | --- |
//! | `Idle` | `ProbePin{p, server, pin}`, `p` known and still without a pin, its server still `server`, `pin ≠ PROBE_PIN` | `Asking` | — |
//! | `Idle` | `ProbePin` with `pin = PROBE_PIN` | `Idle` | `Notice(FingerprintUnavailable)` |
//! | `Idle` | `ProbePin` for a Profile that now has a pin, or is gone | `Idle` | — |
//! | `Idle` | `ProbePin` for a pinless Profile whose server is no longer `server` | `Idle` | `Notice(PinNotSaved)` |
//! | `Idle` | `State(Exited{p, CertMismatch{P} or CertUntrusted{P}, at})`, `(p, at)` new, `p` known, one presenter `X` = `p`'s server, stored `S ≠ P`, `P ≠ PROBE_PIN` | `Alerting` | `Alert{p, name}` |
//! | `Idle` | the same with no stored pin | `Asking{P}` | — |
//! | `Idle` | the same with `P = S`, `P = PROBE_PIN`, `p` unknown, no single presenter, or a presenter ≠ `p`'s server | `Idle` | — |
//! | `Alerting` | `Alert(Cancel)` | `Idle` | — |
//! | `Alerting` | `Alert(ShowDetails)` | `Details{confirmed: false}` | — |
//! | `Asking` | `Msg(Trust)` | `Storing` | `StorePin{expected: None}` |
//! | `Asking`, `Details` | `Msg(Cancel)`, `Msg(CloseRequested)` | `Idle` | — |
//! | `Details` | `Msg(SetConfirmed(b))` | `Details{confirmed: b}` | — |
//! | `Details{confirmed: true}` | `Msg(TrustNewKey)` | `Storing` | `StorePin{expected: Some(S)}` |
//! | `Storing{p, pin}` | `PinResult(Pinned{p, pin})` | `Idle` | `Connect(p)` |
//! | `Storing{p}` | `PinResult(Refused{p})` | `Idle` | `Notice(PinNotSaved)` |
//! | any | `Quit` | `Idle` | — |
//! | every other pair (a trust request while not `Idle`, `Alert` outside `Alerting`, `TrustNewKey` unconfirmed, a result for another id or pin, …) | same | — |
//!
//! Every `Exited` state is remembered as the last `(p, at)` seen, whatever the flow's state, so a
//! re-sent `Exited` (a resubscription's first event) alerts once.
//!
//! Presenters (round 2, F1). A pin is paired only with the server that presented it, by
//! construction: the flow's subject (the host the dialog shows and `StorePin.server`) is built
//! only by `Subject::presented_by(profile, server)`, which returns `None` unless the Profile's
//! current server equals the presenting server. The presenting server is (closed list):
//!
//! - for `ProbePin`, the server the probe was sent for (`ProbePin.server`);
//! - for a certificate `Exited{p}`, the one server of the `Connect` frames the Agent built for
//!   `p` since `p`'s previous `Exited`, `Suspended` (task 014) or the user's `Disconnect` of `p`
//!   (each frame is
//!   announced by `ConnectBuilt{p, server}` before it is written to the Helper, so it is fed
//!   before any state of its Tunnel). No frame, or frames for two servers: no presenter, and the
//!   `Exited` opens nothing (the menu still shows its exit reason).
//!
//! `ConnectBuilt` and `UserDisconnect` change no flow state and return no effect, in every state.
//! At most two distinct servers are kept per Profile (two already mean "no single presenter"),
//! and only for Profiles in the list. `busy()` is `true` in every
//! state but `Idle` (the menu freezes its Profile items). Every pin here is a 001-validated
//! [`Fingerprint`].

#[cfg(test)]
mod tests;

use crate::ipc::{ExitReason, TunnelState};
use crate::openconnect::PROBE_PIN;
use crate::profile::{Fingerprint, PinnedProfile, Profile, ProfileId, ServerUrl};
use crate::ui_model::Notice;

/// How a connect of a Profile proceeds (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// A pin is stored: connect with it.
    Connect(PinnedProfile),
    /// No pin is stored: probe the server first.
    Probe(Profile),
}

/// The route of `profile`: [`Route::Probe`] exactly when it has no stored pin.
#[must_use]
pub fn route(profile: Profile) -> Route {
    match PinnedProfile::try_from(profile) {
        Ok(pinned) => Route::Connect(pinned),
        Err(profile) => Route::Probe(profile),
    }
}

/// The answer to the mismatch alert (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MismatchChoice {
    /// `Cancel` (the default: Return and Escape).
    Cancel,
    /// `Show Details…`.
    ShowDetails,
}

/// A message from the trust window (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrustMsg {
    /// `Trust and Connect` (first use).
    Trust,
    /// `Trust New Key` (replace).
    TrustNewKey,
    /// The `Replace the pinned key for <name>` checkbox changed.
    SetConfirmed(bool),
    /// `Cancel`, Return or Escape.
    Cancel,
    /// The window's close button.
    CloseRequested,
}

/// How a `Pin` job ended, as the flow needs it (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinResult {
    /// The pin was stored for this Profile.
    Pinned {
        /// The Profile.
        id: ProfileId,
        /// The stored pin.
        pin: Fingerprint,
    },
    /// The store refused (gone, changed, or a store error); nothing was written.
    Refused {
        /// The Profile.
        id: ProfileId,
    },
}

/// What the flow reacts to (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrustInput {
    /// The probe of Profile `id`, sent for `server`, read this pin.
    ProbePin {
        /// The Profile.
        id: ProfileId,
        /// The server the probe was sent for (the presenter).
        server: ServerUrl,
        /// The presented pin.
        pin: Fingerprint,
    },
    /// The Agent built a `Connect` frame of Profile `id` for `server` (before writing it).
    ConnectBuilt {
        /// The Profile.
        id: ProfileId,
        /// The frame's server.
        server: ServerUrl,
    },
    /// The user's `Disconnect` of Profile `id` (its Tunnel ends with `Idle`, not `Exited`).
    UserDisconnect(ProfileId),
    /// A Tunnel state from the Helper's stream.
    State(TunnelState),
    /// The mismatch alert's answer.
    Alert(MismatchChoice),
    /// A trust window message.
    Msg(TrustMsg),
    /// A `Pin` job's result.
    PinResult(PinResult),
    /// The Agent quits.
    Quit,
}

/// What the caller does (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrustEffect {
    /// Run a `Pin` job: store `pin` for `id` if its server is still `server` and its pin still
    /// `expected`.
    StorePin {
        /// The Profile.
        id: ProfileId,
        /// The server the pin was presented by.
        server: ServerUrl,
        /// The pin the user saw stored (`None` on first use).
        expected: Option<Fingerprint>,
        /// The pin to store.
        pin: Fingerprint,
    },
    /// Start a user connect of this Profile (its pin is now stored).
    Connect(ProfileId),
    /// Show the mismatch alert for this Profile name (modal), then feed its answer.
    Alert {
        /// The Profile.
        id: ProfileId,
        /// Its name, for the alert text.
        name: String,
    },
    /// Show this notice in the menu.
    Notice(Notice),
}

/// What the trust window shows (closed list of modes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrustView {
    /// The first-use dialog.
    FirstUse {
        /// `<name> · <host>`.
        text: String,
        /// The presented pin.
        pin: String,
    },
    /// The replace view after the mismatch alert.
    Replace {
        /// `<name> · <host>`.
        text: String,
        /// The pinned key.
        stored: String,
        /// The presented key.
        presented: String,
        /// The checkbox label, `Replace the pinned key for <name>`.
        confirm_label: String,
        /// Whether the checkbox is ticked (`Trust New Key` is enabled only then).
        confirmed: bool,
    },
}

/// The first-use dialog's title.
pub const FIRST_USE_TITLE: &str = "Trust this server?";
/// The replace view's title.
pub const REPLACE_TITLE: &str = "Server identity changed";
/// The first-use trust button.
pub const TRUST_BUTTON: &str = "Trust and Connect";
/// The replace trust button.
pub const TRUST_NEW_KEY_BUTTON: &str = "Trust New Key";
/// The default button of both modes.
pub const CANCEL_BUTTON: &str = "Cancel";

impl TrustView {
    /// The window title.
    #[must_use]
    pub const fn title(&self) -> &'static str {
        match self {
            Self::FirstUse { .. } => FIRST_USE_TITLE,
            Self::Replace { .. } => REPLACE_TITLE,
        }
    }

    /// The trust button's label and whether it is enabled.
    #[must_use]
    pub const fn trust_button(&self) -> (&'static str, bool) {
        match self {
            Self::FirstUse { .. } => (TRUST_BUTTON, true),
            Self::Replace { confirmed, .. } => (TRUST_NEW_KEY_BUTTON, *confirmed),
        }
    }

    /// The message the trust button sends.
    #[must_use]
    pub const fn trust_msg(&self) -> TrustMsg {
        match self {
            Self::FirstUse { .. } => TrustMsg::Trust,
            Self::Replace { .. } => TrustMsg::TrustNewKey,
        }
    }
}

/// Who a flow is about.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Subject {
    id: ProfileId,
    name: String,
    host: String,
    server: ServerUrl,
}

impl Subject {
    /// The subject of a pin `presenter` presented, for Profile `p`: `None` unless `p`'s server
    /// is `presenter` (the only constructor, so every subject's server presented its pin).
    fn presented_by(p: &Profile, presenter: &ServerUrl) -> Option<Self> {
        (p.fields().server_url() == presenter).then(|| Self {
            id: p.id(),
            name: p.fields().name().as_str().to_owned(),
            host: presenter.host().to_owned(),
            server: presenter.clone(),
        })
    }

    fn text(&self) -> String {
        format!("{} · {}", self.name, self.host)
    }
}

/// The flow's state (closed list; see the module docs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrustState {
    /// No flow.
    Idle,
    /// The first-use dialog is open.
    Asking {
        /// Who.
        who: SubjectView,
        /// The presented pin.
        pin: Fingerprint,
    },
    /// The mismatch alert is up.
    Alerting {
        /// Who.
        who: SubjectView,
        /// The stored pin.
        stored: Fingerprint,
        /// The presented pin.
        presented: Fingerprint,
    },
    /// The replace view is open.
    Details {
        /// Who.
        who: SubjectView,
        /// The stored pin.
        stored: Fingerprint,
        /// The presented pin.
        presented: Fingerprint,
        /// The checkbox.
        confirmed: bool,
    },
    /// A `Pin` job is in flight.
    Storing {
        /// The Profile.
        id: ProfileId,
        /// The pin being stored.
        pin: Fingerprint,
    },
}

/// Who a flow is about, as the state holds it (opaque).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubjectView(Subject);

impl SubjectView {
    /// The Profile id.
    #[must_use]
    pub const fn id(&self) -> ProfileId {
        self.0.id
    }
}

/// The trust flow. See the module docs.
#[derive(Debug, Clone, Default)]
pub struct TrustModel {
    state: Option<TrustState>,
    last_exit: Option<(ProfileId, u64)>,
    built: Vec<(ProfileId, Vec<ServerUrl>)>,
}

impl TrustModel {
    /// An idle flow.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            state: None,
            last_exit: None,
            built: Vec::new(),
        }
    }

    /// The current state.
    #[must_use]
    pub fn state(&self) -> &TrustState {
        self.state.as_ref().unwrap_or(&TrustState::Idle)
    }

    /// `true` in every state but `Idle`.
    #[must_use]
    pub fn busy(&self) -> bool {
        !matches!(self.state(), TrustState::Idle)
    }

    /// What the trust window shows; `None` while `Idle`, `Alerting` or `Storing`.
    #[must_use]
    pub fn view(&self) -> Option<TrustView> {
        match self.state() {
            TrustState::Asking { who, pin } => Some(TrustView::FirstUse {
                text: who.0.text(),
                pin: pin.as_str().to_owned(),
            }),
            TrustState::Details {
                who,
                stored,
                presented,
                confirmed,
            } => Some(TrustView::Replace {
                text: who.0.text(),
                stored: stored.as_str().to_owned(),
                presented: presented.as_str().to_owned(),
                confirm_label: format!("Replace the pinned key for {}", who.0.name),
                confirmed: *confirmed,
            }),
            TrustState::Idle | TrustState::Alerting { .. } | TrustState::Storing { .. } => None,
        }
    }

    /// Feeds one input; `profiles` is the Agent's current Profile list.
    #[allow(
        clippy::too_many_lines,
        reason = "one flat match: the transition table of the module docs"
    )]
    pub fn step(&mut self, input: TrustInput, profiles: &[Profile]) -> Vec<TrustEffect> {
        let find = |id: ProfileId| profiles.iter().find(|p| p.id() == id);
        let mut origin = None;
        match &input {
            TrustInput::ConnectBuilt { id, server } => {
                self.note_built(*id, server, profiles);
                return Vec::new();
            }
            TrustInput::UserDisconnect(id) => {
                self.take_built(*id);
                return Vec::new();
            }
            // A Tunnel parked for sleep (task 014) has ended: its frames are done, and the
            // wake's attempt announces its own.
            TrustInput::State(TunnelState::Suspended { profile_id, .. }) => {
                self.take_built(*profile_id);
            }
            TrustInput::State(TunnelState::Exited { profile_id, at, .. }) => {
                let key = (*profile_id, *at);
                if self.last_exit == Some(key) {
                    return Vec::new();
                }
                self.last_exit = Some(key);
                origin = match self.take_built(*profile_id).as_slice() {
                    [one] => Some(one.clone()),
                    _ => None,
                };
            }
            _ => {}
        }
        let state = self.state.take().unwrap_or(TrustState::Idle);
        let (next, effects) = match (state, input) {
            (TrustState::Idle, TrustInput::ProbePin { pin, .. }) if pin.as_str() == PROBE_PIN => (
                TrustState::Idle,
                vec![TrustEffect::Notice(Notice::FingerprintUnavailable)],
            ),
            (TrustState::Idle, TrustInput::ProbePin { id, server, pin }) => {
                match find(id).filter(|p| p.fields().server_fingerprint().is_none()) {
                    None => (TrustState::Idle, vec![]),
                    Some(p) => match Subject::presented_by(p, &server) {
                        Some(who) => (
                            TrustState::Asking {
                                who: SubjectView(who),
                                pin,
                            },
                            vec![],
                        ),
                        None => (
                            TrustState::Idle,
                            vec![TrustEffect::Notice(Notice::PinNotSaved)],
                        ),
                    },
                }
            }
            (
                TrustState::Idle,
                TrustInput::State(TunnelState::Exited {
                    profile_id,
                    reason:
                        ExitReason::CertMismatch { pin: presented }
                        | ExitReason::CertUntrusted { pin: presented },
                    ..
                }),
            ) if presented.as_str() != PROBE_PIN => match find(profile_id).and_then(|p| {
                origin
                    .as_ref()
                    .and_then(|x| Subject::presented_by(p, x))
                    .map(|who| (p, who))
            }) {
                None => (TrustState::Idle, vec![]),
                Some((p, who)) => match p.fields().server_fingerprint() {
                    None => (
                        TrustState::Asking {
                            who: SubjectView(who),
                            pin: presented,
                        },
                        vec![],
                    ),
                    Some(stored) if *stored == presented => (TrustState::Idle, vec![]),
                    Some(stored) => {
                        let effect = TrustEffect::Alert {
                            id: who.id,
                            name: who.name.clone(),
                        };
                        (
                            TrustState::Alerting {
                                who: SubjectView(who),
                                stored: stored.clone(),
                                presented,
                            },
                            vec![effect],
                        )
                    }
                },
            },
            (TrustState::Alerting { .. }, TrustInput::Alert(MismatchChoice::Cancel)) => {
                (TrustState::Idle, vec![])
            }
            (
                TrustState::Alerting {
                    who,
                    stored,
                    presented,
                },
                TrustInput::Alert(MismatchChoice::ShowDetails),
            ) => (
                TrustState::Details {
                    who,
                    stored,
                    presented,
                    confirmed: false,
                },
                vec![],
            ),
            (TrustState::Asking { who, pin }, TrustInput::Msg(TrustMsg::Trust)) => {
                let effect = TrustEffect::StorePin {
                    id: who.0.id,
                    server: who.0.server.clone(),
                    expected: None,
                    pin: pin.clone(),
                };
                (TrustState::Storing { id: who.0.id, pin }, vec![effect])
            }
            (
                TrustState::Details {
                    who,
                    stored,
                    presented,
                    ..
                },
                TrustInput::Msg(TrustMsg::SetConfirmed(confirmed)),
            ) => (
                TrustState::Details {
                    who,
                    stored,
                    presented,
                    confirmed,
                },
                vec![],
            ),
            (
                TrustState::Details {
                    who,
                    stored,
                    presented,
                    confirmed: true,
                },
                TrustInput::Msg(TrustMsg::TrustNewKey),
            ) => {
                let effect = TrustEffect::StorePin {
                    id: who.0.id,
                    server: who.0.server.clone(),
                    expected: Some(stored),
                    pin: presented.clone(),
                };
                (
                    TrustState::Storing {
                        id: who.0.id,
                        pin: presented,
                    },
                    vec![effect],
                )
            }
            (
                TrustState::Storing { id, pin },
                TrustInput::PinResult(PinResult::Pinned {
                    id: got,
                    pin: stored,
                }),
            ) if got == id && stored == pin => (TrustState::Idle, vec![TrustEffect::Connect(id)]),
            (
                TrustState::Storing { id, .. },
                TrustInput::PinResult(PinResult::Refused { id: got }),
            ) if got == id => (
                TrustState::Idle,
                vec![TrustEffect::Notice(Notice::PinNotSaved)],
            ),
            (
                TrustState::Asking { .. } | TrustState::Details { .. },
                TrustInput::Msg(TrustMsg::Cancel | TrustMsg::CloseRequested),
            )
            | (_, TrustInput::Quit) => (TrustState::Idle, vec![]),
            (state, _) => (state, vec![]),
        };
        self.state = Some(next);
        effects
    }

    /// Notes a `Connect` frame of `id` for `server`: kept only for a listed Profile, at most two
    /// distinct servers per Profile; entries of Profiles no longer listed are dropped.
    fn note_built(&mut self, id: ProfileId, server: &ServerUrl, profiles: &[Profile]) {
        self.built
            .retain(|(p, _)| profiles.iter().any(|listed| listed.id() == *p));
        if !profiles.iter().any(|p| p.id() == id) {
            return;
        }
        match self.built.iter_mut().find(|(p, _)| *p == id) {
            Some((_, servers)) => {
                if servers.len() < 2 && !servers.contains(server) {
                    servers.push(server.clone());
                }
            }
            None => self.built.push((id, vec![server.clone()])),
        }
    }

    /// Takes the servers of the `Connect` frames noted for `id` (empty when none).
    fn take_built(&mut self, id: ProfileId) -> Vec<ServerUrl> {
        match self.built.iter().position(|(p, _)| *p == id) {
            Some(i) => self.built.swap_remove(i).1,
            None => Vec::new(),
        }
    }
}
