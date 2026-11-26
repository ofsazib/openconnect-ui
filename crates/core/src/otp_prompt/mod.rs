//! The one-time code dialog's view model (task 018): one state value, [`OtpState`], updated by
//! messages and events, and a pure function from it to what the dialog draws ([`OtpView`]). No OS
//! call, no egui, no thread: the `ProvideOtp` and the cancel's `Disconnect` are [`OtpEffect`]s
//! the caller carries out.
//!
//! Phases (closed): hidden, `Editing(p)` (waits for the code) and `Sending(p)` (its `ProvideOtp`
//! is in flight). Transitions (closed; every pair not listed changes nothing and returns no
//! effect):
//!
//! | phase | input | next | effects |
//! | --- | --- | --- | --- |
//! | any | `on_requested(p, label)` | `Editing(p)`, empty field, a new focus id, the countdown from now | `Show` |
//! | `Editing` | `Connect`, the code rule refuses | unchanged, inline error | — |
//! | `Editing(p)` | `Connect`, valid | `Sending(p)`, field cleared | `Send{p, code}` |
//! | `Editing(p)` | `Cancel`, `CloseRequested`, its window could not be opened | hidden | `Close`, `Cancel{p}` |
//! | `Sending` | `CloseRequested` | hidden | `Close` |
//! | `Sending` | `on_sent` (any outcome) | hidden | `Close` |
//! | `Editing(p)`, `Sending(p)` | Tunnel state `AwaitingOtp{p}` | unchanged | — |
//! | `Editing`, `Sending` | any other Tunnel state | hidden | `Close` |
//! | `Sending` | the Helper went down | hidden | `Close` |
//! | open | Profiles changed | the title's name updated (`unknown Profile` when gone) | — |
//! | open | the Agent quits | hidden | — |
//!
//! The view: title `Code for <name>`, hint `The server asks: "<label>"`, the code field (editable
//! only in `Editing`, not masked), `<s> s left` (whole seconds left of [`OTP_WAIT`] since the
//! request reached the Agent, rounded up, never below 0), the inline error, `Connect` (enabled
//! in `Editing` with a non-empty field) and `Cancel` (enabled in `Editing`).
//!
//! The typed code lives only in a [`PasswordBuffer`] (zeroized when replaced or dropped) and in
//! the [`OtpCode`] moved into `Send`. Log lines carry the Profile id and fixed kinds only: no
//! name, label or code.

#[cfg(test)]
mod tests;

use std::fmt;
use std::time::{Duration, Instant};

use secrecy::SecretString;

use crate::ipc::{OtpCode, OtpLabel, OtpRule, TunnelState};
use crate::profile::{Profile, ProfileId, ProfileName};
use crate::settings_model::{PasswordBuffer, Secret};
use crate::tunnel::OTP_WAIT;

/// The name shown for a Profile the Agent does not list.
pub const UNKNOWN_PROFILE: &str = "unknown Profile";

/// The inline error text of a code rule (closed table).
#[must_use]
pub const fn rule_text(rule: OtpRule) -> &'static str {
    match rule {
        OtpRule::Empty => "Required",
        OtpRule::TooLong => "At most 64 characters",
        OtpRule::NotAllowed => "Letters, digits and symbols only, no spaces",
    }
}

/// A message from the dialog (closed list). No message carries typed text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OtpMsg {
    /// `Connect` (or Return).
    Connect,
    /// `Cancel` (or Escape).
    Cancel,
    /// The window's close button.
    CloseRequested,
}

/// How the `ProvideOtp` ended on the Agent's side (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OtpOutcome {
    /// The Helper wrote the code (`Connecting`).
    Sent,
    /// The Helper was not asking for a code any more (`Refused{NotAwaitingOtp}`).
    NotAwaiting,
    /// Any other reply, or the command failed.
    Failed,
}

impl OtpOutcome {
    /// The kind, for logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Sent => "sent",
            Self::NotAwaiting => "not_awaiting",
            Self::Failed => "failed",
        }
    }
}

/// What the caller does (closed list). `Debug` prints no code (its own `Debug` is redacted).
#[derive(Debug, PartialEq, Eq)]
pub enum OtpEffect {
    /// Open the window, or focus it when it is open.
    Show,
    /// Close the window.
    Close,
    /// Send `ProvideOtp { code }`, on a worker.
    Send {
        /// The Profile the code is for.
        profile_id: ProfileId,
        /// The code.
        code: OtpCode,
    },
    /// The user cancelled: tell the Reconnect policy, then send `Disconnect`.
    Cancel {
        /// The Profile.
        profile_id: ProfileId,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Editing,
    Sending,
}

struct Open {
    profile_id: ProfileId,
    name: Option<ProfileName>,
    label: OtpLabel,
    buffer: PasswordBuffer,
    error: Option<OtpRule>,
    opened_at: Instant,
    focus: u64,
    phase: Phase,
}

/// What the dialog draws.
#[derive(Clone, PartialEq, Eq)]
pub struct OtpView {
    /// `Code for <name>`.
    pub title: String,
    /// `The server asks: "<label>"`.
    pub hint: String,
    /// `<s> s left`.
    pub countdown: String,
    /// The inline error.
    pub error: Option<&'static str>,
    /// The code field is editable.
    pub field: bool,
    /// `Connect` is enabled.
    pub connect: bool,
    /// `Cancel` is enabled.
    pub cancel: bool,
    /// Changes on each open; the renderer focuses the field once per value.
    pub focus: u64,
}

impl fmt::Debug for OtpView {
    /// Prints the flags; the title, the hint and the error text are left out.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OtpView")
            .field("field", &self.field)
            .field("connect", &self.connect)
            .field("cancel", &self.cancel)
            .finish_non_exhaustive()
    }
}

/// Why the dialog closed (closed list, for logs).
#[derive(Debug, Clone, Copy)]
enum CloseReason {
    Cancel,
    CloseButton,
    Sent,
    TunnelState,
    HelperDown,
    WindowFailed,
    Quit,
}

impl CloseReason {
    const fn kind(self) -> &'static str {
        match self {
            Self::Cancel => "cancel",
            Self::CloseButton => "close_button",
            Self::Sent => "sent",
            Self::TunnelState => "tunnel_state",
            Self::HelperDown => "helper_down",
            Self::WindowFailed => "window_failed",
            Self::Quit => "quit",
        }
    }
}

/// The code dialog's one state value. See the module docs.
#[derive(Default)]
pub struct OtpState {
    open: Option<Open>,
    next_focus: u64,
}

impl fmt::Debug for OtpState {
    /// Prints the Profile id and the phase only.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut d = f.debug_struct("OtpState");
        match &self.open {
            None => d.field("phase", &"Hidden"),
            Some(o) => d
                .field("profile_id", &o.profile_id)
                .field("phase", &o.phase),
        };
        d.finish_non_exhaustive()
    }
}

impl OtpState {
    /// A hidden dialog.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The Profile of the open dialog.
    #[must_use]
    pub fn profile(&self) -> Option<ProfileId> {
        self.open.as_ref().map(|o| o.profile_id)
    }

    /// The Helper asks a code for `profile_id` (whose Profile is `profile`, when the Agent lists
    /// it), with `label`; the countdown starts at `now`.
    pub fn on_requested(
        &mut self,
        profile_id: ProfileId,
        profile: Option<&Profile>,
        label: OtpLabel,
        now: Instant,
    ) -> Vec<OtpEffect> {
        self.next_focus = self.next_focus.wrapping_add(1);
        let reused = self.open.is_some();
        self.open = Some(Open {
            profile_id,
            name: profile.map(|p| p.fields().name().clone()),
            label,
            buffer: PasswordBuffer::new(),
            error: None,
            opened_at: now,
            focus: self.next_focus,
            phase: Phase::Editing,
        });
        tracing::info!(event = "otp_prompt_opened", profile_id = %profile_id, reused);
        vec![OtpEffect::Show]
    }

    fn close(&mut self, why: CloseReason) -> Option<Open> {
        let o = self.open.take()?;
        tracing::info!(event = "otp_prompt_closed", profile_id = %o.profile_id, reason = why.kind());
        Some(o)
    }

    fn close_effects(&mut self, why: CloseReason) -> Vec<OtpEffect> {
        match self.close(why) {
            Some(_) => vec![OtpEffect::Close],
            None => Vec::new(),
        }
    }

    fn cancel(&mut self, why: CloseReason) -> Vec<OtpEffect> {
        match self.close(why) {
            Some(o) => vec![
                OtpEffect::Close,
                OtpEffect::Cancel {
                    profile_id: o.profile_id,
                },
            ],
            None => Vec::new(),
        }
    }

    /// A message from the dialog. See the module table.
    pub fn update(&mut self, msg: OtpMsg) -> Vec<OtpEffect> {
        let Some(o) = &mut self.open else {
            return Vec::new();
        };
        match (o.phase, msg) {
            (Phase::Editing, OtpMsg::Connect) => {
                match OtpCode::parse(SecretString::from(o.buffer.as_str().to_owned())) {
                    Ok(code) => {
                        o.buffer.clear();
                        o.error = None;
                        o.phase = Phase::Sending;
                        tracing::info!(event = "otp_prompt_send", profile_id = %o.profile_id);
                        vec![OtpEffect::Send {
                            profile_id: o.profile_id,
                            code,
                        }]
                    }
                    Err(rule) => {
                        o.error = Some(rule);
                        Vec::new()
                    }
                }
            }
            (Phase::Editing, OtpMsg::Cancel) => self.cancel(CloseReason::Cancel),
            (Phase::Editing, OtpMsg::CloseRequested) => self.cancel(CloseReason::CloseButton),
            (Phase::Sending, OtpMsg::CloseRequested) => {
                self.close_effects(CloseReason::CloseButton)
            }
            (Phase::Sending, OtpMsg::Connect | OtpMsg::Cancel) => Vec::new(),
        }
    }

    /// How the `ProvideOtp` ended: `Sending` closes, whatever the outcome.
    pub fn on_sent(&mut self, outcome: OtpOutcome) -> Vec<OtpEffect> {
        match &self.open {
            Some(o) if o.phase == Phase::Sending => {
                tracing::info!(event = "otp_prompt_sent", profile_id = %o.profile_id, outcome = outcome.kind());
                self.close_effects(CloseReason::Sent)
            }
            Some(_) | None => Vec::new(),
        }
    }

    /// A Tunnel state from the `Subscribe` stream: only `AwaitingOtp` of the dialog's Profile
    /// keeps it open.
    pub fn on_state(&mut self, state: &TunnelState) -> Vec<OtpEffect> {
        let Some(o) = &self.open else {
            return Vec::new();
        };
        match state {
            TunnelState::AwaitingOtp { profile_id } if *profile_id == o.profile_id => Vec::new(),
            TunnelState::Idle {}
            | TunnelState::Connecting { .. }
            | TunnelState::AwaitingOtp { .. }
            | TunnelState::Connected { .. }
            | TunnelState::Disconnecting {}
            | TunnelState::Suspended { .. }
            | TunnelState::Exited { .. } => self.close_effects(CloseReason::TunnelState),
        }
    }

    /// The Helper could not be reached, or its stream failed: `Sending` closes; `Editing` stays.
    pub fn on_helper_down(&mut self) -> Vec<OtpEffect> {
        match &self.open {
            Some(o) if o.phase == Phase::Sending => self.close_effects(CloseReason::HelperDown),
            Some(_) | None => Vec::new(),
        }
    }

    /// The Profiles changed: the title's name follows.
    pub fn on_profiles(&mut self, list: &[Profile]) {
        if let Some(o) = &mut self.open {
            o.name = list
                .iter()
                .find(|p| p.id() == o.profile_id)
                .map(|p| p.fields().name().clone());
        }
    }

    /// The dialog's window could not be opened: as `Cancel` while editing.
    pub fn on_window_failed(&mut self) -> Vec<OtpEffect> {
        match &self.open {
            Some(o) if o.phase == Phase::Editing => self.cancel(CloseReason::WindowFailed),
            Some(_) => self.close_effects(CloseReason::WindowFailed),
            None => Vec::new(),
        }
    }

    /// The Agent quits: the dialog is dropped, nothing is sent.
    pub fn on_quit(&mut self) {
        let _ = self.close(CloseReason::Quit);
    }

    /// The code field as the renderer gets it: [`Secret::Edit`] only while editing.
    pub fn edit(&mut self) -> Option<Secret<'_>> {
        let o = self.open.as_mut()?;
        Some(match o.phase {
            Phase::Editing => Secret::Edit(&mut o.buffer),
            Phase::Sending => Secret::Show(&o.buffer),
        })
    }

    /// The whole seconds left of [`OTP_WAIT`] at `now`, rounded up.
    fn secs_left(opened_at: Instant, now: Instant) -> u64 {
        let left = OTP_WAIT.saturating_sub(now.saturating_duration_since(opened_at));
        u64::try_from(left.as_nanos().div_ceil(1_000_000_000)).unwrap_or(u64::MAX)
    }

    /// What the dialog draws at `now`, while it is open.
    #[must_use]
    pub fn view(&self, now: Instant) -> Option<OtpView> {
        let o = self.open.as_ref()?;
        let editing = o.phase == Phase::Editing;
        let name = o.name.as_ref().map_or(UNKNOWN_PROFILE, ProfileName::as_str);
        Some(OtpView {
            title: format!("Code for {name}"),
            hint: format!("The server asks: \"{}\"", o.label.as_str()),
            countdown: format!("{} s left", Self::secs_left(o.opened_at, now)),
            error: o.error.map(rule_text),
            field: editing,
            connect: editing && !o.buffer.is_empty(),
            cancel: editing,
            focus: o.focus,
        })
    }

    /// The next time the countdown changes after `now`, while it is open and above 0.
    #[must_use]
    pub fn next_deadline(&self, now: Instant) -> Option<Instant> {
        let o = self.open.as_ref()?;
        let elapsed = now.saturating_duration_since(o.opened_at);
        if elapsed >= OTP_WAIT {
            return None;
        }
        let k = elapsed.as_secs() + 1;
        Some(o.opened_at + Duration::from_secs(k))
    }
}
