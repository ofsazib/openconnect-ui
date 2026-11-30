//! The password prompt's view model (task 012): one state value, [`PromptState`], updated by
//! messages and events, and a pure function from it to what the dialog draws ([`PromptView`]).
//! No OS call, no egui, no thread: the Keychain check, the `Connect` and the Keychain `set` it
//! asks for are [`PromptEffect`]s the caller carries out.
//!
//! Phases (closed): hidden, `Editing` (waits for input) and `Connecting` (its own `Connect` is in
//! flight). Transitions (closed; every pair not listed changes nothing and returns no effect):
//!
//! | phase | input | next | effects |
//! | --- | --- | --- | --- |
//! | hidden | `open(p, cause)` | `Editing(p, cause)`, field empty, Remember = the remembered choice for `p` (else off) | `Show`, `Probe` |
//! | `Editing` | `open(q, cause)` | `Editing(q, cause)`, field and error cleared, Remember prefilled again | `Show`, `Probe` |
//! | `Connecting(p)` | `open(p, AuthFailed)` or `open(p, CodeRejected)` | `Editing(p, AuthFailed)`, field empty, Remember kept, a new probe id (a late check answer changes nothing) | `Show` |
//! | `Connecting(p)` | any other `open` | unchanged (logged `password_prompt_busy`) | — |
//! | `Editing` | `Connect`, the password rule refuses | unchanged, inline error | — |
//! | `Editing(p)` | `Connect`, valid | `Connecting(p)`, field cleared, the choice of Remember remembered for `p` | `Connect` |
//! | `Editing` | `Cancel` | hidden | `Close` |
//! | `Editing`, `Connecting` | `CloseRequested` | hidden | `Close` |
//! | `Editing` | `SetRemember(b)` | Remember = `b`, marked as touched | — |
//! | `Editing` | probe answer `Ok(true)` of the current probe, Remember not touched | Remember on | — |
//! | `Editing` | Tunnel state `Connecting`, `AwaitingOtp`, `Connected` (any Profile), `Disconnecting` | hidden | `Close` |
//! | `Editing` | Tunnel state `Idle`, `Exited`, `Suspended` (any Profile; task 014) | unchanged | — |
//! | `Connecting` | the start was refused | hidden | `Close` |
//! | `Connecting` | its click's outcome other than `Sent` | hidden | `Close` |
//! | `Connecting(p)` | `Connecting{p}` | `p`'s `Connecting` seen | — |
//! | `Connecting(p)` | `AwaitingOtp{p}` (task 018) | `p`'s `Connecting` seen, the run asked a code (the code dialog opens beside it) | — |
//! | `Connecting(p)` | `Connected{p}` | hidden | `Store` (only with Remember on), `Close` |
//! | `Connecting(p)`, seen | `Exited{p, AuthFailed}` | `Editing(p, AuthFailed)` as the `open` row (`CodeRejected` when the run asked a code) | `Show` |
//! | `Connecting(p)`, seen | `Exited{p, other}`, `Suspended{p}` (task 014), `Idle` | hidden | `Close` |
//! | `Connecting(p)`, not seen | `Idle`, `Exited` or `Suspended` of any Profile (the start state re-sent) | unchanged | — |
//! | `Connecting(p)` | `Connecting`/`AwaitingOtp`/`Connected` of another Profile, `Exited` or `Suspended` of another Profile after `p`'s `Connecting`, `Disconnecting` | hidden | `Close` |
//! | `Connecting` | the Helper went down | hidden | `Close` |
//! | open for `p` | Profiles without `p` | hidden | `Close` |
//! | open | its window could not be opened | hidden | `Close` |
//!
//! [`PromptEffect::Store`] is built in exactly one place: `Connecting(p)` + `Connected{p}` with
//! Remember on. The only [`Password`] the state holds lives in the `Connecting` phase and is
//! moved into that effect or dropped (zeroized) with the phase.
//!
//! The typed text lives only in a [`PasswordBuffer`]; the renderer edits it only through
//! [`PromptState::edit`], which hands it over as [`Secret::Edit`] in `Editing` only.
//!
//! Log lines (closed fields): `password_prompt_opened` (`profile_id`, `cause`, `reused`),
//! `password_prompt_closed` (`profile_id`, `reason`), `password_prompt_busy` (`profile_id`,
//! `cause`), `password_prompt_connect` (`profile_id`). No name, username or typed text.

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::fmt;

use secrecy::SecretString;

use crate::credentials::{CredentialError, Password, PasswordRule};
use crate::ipc::{ExitReason, TunnelState};
use crate::profile::{Profile, ProfileId, ProfileName, Username};
use crate::settings_model::text::password_text;
use crate::settings_model::{PasswordBuffer, Secret};
pub use crate::ui_model::{Cause, SaveOutcome};
use crate::ui_model::{ClickId, ConnectOutcome};

/// The failure line after a rejection.
pub const FAILED_TEXT: &str = "Authentication failed — try again";
/// The failure line after a rejection in a run that asked a one-time code (task 018).
pub const FAILED_CODE_TEXT: &str = "The password or code was rejected — try again";
/// The text while the dialog's `Connect` is in flight.
pub const CONNECTING_TEXT: &str = "Connecting…";

/// The window title for the Profile named `name`.
#[must_use]
pub fn title_text(name: &str) -> String {
    format!("Connect to {name}")
}

/// The id of one Keychain check of the dialog; only [`PromptState`] makes one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProbeId(u64);

/// A message from the dialog (closed list). No message carries typed text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptMsg {
    /// `Connect` (or Return).
    Connect,
    /// `Cancel` (or Escape).
    Cancel,
    /// The window's close button.
    CloseRequested,
    /// `Remember password` changed.
    SetRemember(bool),
}

/// What the caller does (closed list). `Debug` prints no secret, name or username (each field's
/// own `Debug` is redacted).
#[derive(Debug)]
pub enum PromptEffect {
    /// Open the window, or focus it when it is open.
    Show,
    /// Close the window.
    Close,
    /// Check, on a worker, whether a password is stored for this Profile and username.
    Probe {
        /// The check's id.
        probe: ProbeId,
        /// The Profile.
        profile_id: ProfileId,
        /// Its username.
        username: Username,
    },
    /// Send `Connect` of this Profile with this password.
    Connect {
        /// The Profile.
        profile_id: ProfileId,
        /// A copy of the typed password.
        password: Password,
    },
    /// Store this password for this Profile and the username it was sent with.
    Store {
        /// The Profile.
        profile_id: ProfileId,
        /// The username the connect used.
        username: Username,
        /// The password the gateway accepted.
        password: Password,
    },
}

/// Why the dialog closed (closed list, for logs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CloseReason {
    Cancel,
    CloseButton,
    Connected,
    Outcome,
    TunnelBusy,
    HelperDown,
    ProfileGone,
    StartRefused,
    Quit,
    WindowFailed,
}

impl CloseReason {
    const fn kind(self) -> &'static str {
        match self {
            Self::Cancel => "cancel",
            Self::CloseButton => "close_button",
            Self::Connected => "connected",
            Self::Outcome => "outcome",
            Self::TunnelBusy => "tunnel_busy",
            Self::HelperDown => "helper_down",
            Self::ProfileGone => "profile_gone",
            Self::StartRefused => "start_refused",
            Self::Quit => "quit",
            Self::WindowFailed => "window_failed",
        }
    }
}

/// The dialog's `Connect` in flight.
struct InFlight {
    password: Password,
    username: Username,
    remember: bool,
    click: Option<ClickId>,
    seen: bool,
    otp: bool,
}

enum Phase {
    Editing,
    Connecting(InFlight),
}

struct Open {
    profile_id: ProfileId,
    name: ProfileName,
    username: Username,
    cause: Cause,
    buffer: PasswordBuffer,
    remember: bool,
    touched: bool,
    error: Option<PasswordRule>,
    probe: ProbeId,
    focus: u64,
    phase: Phase,
}

/// What the dialog draws.
#[derive(Clone, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "one flag per control the task names"
)]
pub struct PromptView {
    /// The window title: `Connect to <name>`.
    pub title: String,
    /// Whether the failure line is shown.
    pub failed: bool,
    /// The failure line: [`FAILED_TEXT`], or [`FAILED_CODE_TEXT`] for `CodeRejected`.
    pub failed_text: &'static str,
    /// `Password for <username>`, or `Connecting…`.
    pub body: String,
    /// The inline error.
    pub error: Option<&'static str>,
    /// The password field is editable.
    pub field: bool,
    /// `Remember password` is checked.
    pub remember: bool,
    /// `Remember password` can be changed.
    pub remember_enabled: bool,
    /// `Connect` is enabled.
    pub connect: bool,
    /// `Cancel` is enabled.
    pub cancel: bool,
    /// Changes on each open and reopen; the renderer focuses the field once per value.
    pub focus: u64,
}

impl fmt::Debug for PromptView {
    /// Prints the flags; the title, the body and the error text are left out.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PromptView")
            .field("failed", &self.failed)
            .field("error", &self.error.is_some())
            .field("field", &self.field)
            .field("remember", &self.remember)
            .field("connect", &self.connect)
            .field("cancel", &self.cancel)
            .finish_non_exhaustive()
    }
}

/// The password prompt's one state value. See the module docs.
#[derive(Default)]
pub struct PromptState {
    open: Option<Open>,
    remembered: HashMap<ProfileId, bool>,
    next_probe: u64,
    next_focus: u64,
}

impl fmt::Debug for PromptState {
    /// Prints the Profile id, the phase, the cause and flags only.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut d = f.debug_struct("PromptState");
        match &self.open {
            None => d.field("phase", &"Hidden"),
            Some(o) => d
                .field("profile_id", &o.profile_id)
                .field(
                    "phase",
                    &match o.phase {
                        Phase::Editing => "Editing",
                        Phase::Connecting(_) => "Connecting",
                    },
                )
                .field("cause", &o.cause)
                .field("buffer", &o.buffer)
                .field("remember", &o.remember)
                .field("error", &o.error),
        };
        d.finish_non_exhaustive()
    }
}

fn close_effects(o: &Open, why: CloseReason) -> Vec<PromptEffect> {
    tracing::info!(event = "password_prompt_closed", profile_id = %o.profile_id, reason = why.kind());
    vec![PromptEffect::Close]
}

/// A fresh `SecretString` copy of `text`, checked by the password rule.
fn parse_copy(text: &str) -> Result<Password, PasswordRule> {
    match Password::parse(SecretString::from(text.to_owned())) {
        Ok(p) => Ok(p),
        Err(CredentialError::InvalidInput(rule)) => Err(rule),
        // `Password::parse` refuses only with `InvalidInput`; any other error is refused too.
        Err(_) => Err(PasswordRule::Empty),
    }
}

impl PromptState {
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

    /// Whether the dialog's own `Connect` is in flight.
    #[must_use]
    pub fn connecting(&self) -> bool {
        matches!(
            self.open,
            Some(Open {
                phase: Phase::Connecting(_),
                ..
            })
        )
    }

    const fn probe_id(&mut self) -> ProbeId {
        self.next_probe = self.next_probe.wrapping_add(1);
        ProbeId(self.next_probe)
    }

    const fn focus_id(&mut self) -> u64 {
        self.next_focus = self.next_focus.wrapping_add(1);
        self.next_focus
    }

    /// Opens the dialog for `profile` (a trigger). See the module table.
    pub fn open(&mut self, profile: &Profile, cause: Cause) -> Vec<PromptEffect> {
        let id = profile.id();
        if let Some(o) = &self.open
            && let Phase::Connecting(_) = o.phase
        {
            if o.profile_id == id && matches!(cause, Cause::AuthFailed | Cause::CodeRejected) {
                return self.reopen_failed(cause);
            }
            tracing::info!(event = "password_prompt_busy", profile_id = %o.profile_id, cause = cause.kind());
            return Vec::new();
        }
        let reused = self.open.is_some();
        let probe = self.probe_id();
        let focus = self.focus_id();
        let username = profile.fields().username().clone();
        self.open = Some(Open {
            profile_id: id,
            name: profile.fields().name().clone(),
            username: username.clone(),
            cause,
            buffer: PasswordBuffer::new(),
            remember: self.remembered.get(&id).copied().unwrap_or(false),
            touched: false,
            error: None,
            probe,
            focus,
            phase: Phase::Editing,
        });
        tracing::info!(event = "password_prompt_opened", profile_id = %id, cause = cause.kind(), reused);
        vec![
            PromptEffect::Show,
            PromptEffect::Probe {
                probe,
                profile_id: id,
                username,
            },
        ]
    }

    /// `Connecting` → `Editing` with the failure text of `cause`, an empty field and Remember
    /// kept.
    fn reopen_failed(&mut self, cause: Cause) -> Vec<PromptEffect> {
        let focus = self.focus_id();
        let probe = self.probe_id();
        let Some(o) = &mut self.open else {
            return Vec::new();
        };
        let Phase::Connecting(f) = std::mem::replace(&mut o.phase, Phase::Editing) else {
            return Vec::new();
        };
        o.remember = f.remember;
        o.probe = probe;
        drop(f);
        o.cause = cause;
        o.buffer.clear();
        o.error = None;
        o.focus = focus;
        tracing::info!(event = "password_prompt_opened", profile_id = %o.profile_id, cause = cause.kind(), reused = true);
        vec![PromptEffect::Show]
    }

    /// Closes the dialog for `why`; the buffer and any password are dropped (zeroized).
    fn close(&mut self, why: CloseReason) -> Vec<PromptEffect> {
        match self.open.take() {
            Some(o) => close_effects(&o, why),
            None => Vec::new(),
        }
    }

    /// A message from the dialog. See the module table.
    pub fn update(&mut self, msg: PromptMsg) -> Vec<PromptEffect> {
        let Some(o) = &mut self.open else {
            return Vec::new();
        };
        let editing = matches!(o.phase, Phase::Editing);
        match (editing, msg) {
            (true | false, PromptMsg::CloseRequested) => self.close(CloseReason::CloseButton),
            (true, PromptMsg::Connect) => self.connect(),
            (true, PromptMsg::Cancel) => self.close(CloseReason::Cancel),
            (true, PromptMsg::SetRemember(b)) => {
                o.remember = b;
                o.touched = true;
                Vec::new()
            }
            (false, PromptMsg::Connect | PromptMsg::Cancel | PromptMsg::SetRemember(_)) => {
                Vec::new()
            }
        }
    }

    fn connect(&mut self) -> Vec<PromptEffect> {
        let Some(o) = &mut self.open else {
            return Vec::new();
        };
        let (keep, sent) = match (parse_copy(o.buffer.as_str()), parse_copy(o.buffer.as_str())) {
            (Ok(keep), Ok(sent)) => (keep, sent),
            (Err(rule), _) | (_, Err(rule)) => {
                o.error = Some(rule);
                return Vec::new();
            }
        };
        o.buffer.clear();
        o.error = None;
        self.remembered.insert(o.profile_id, o.remember);
        o.phase = Phase::Connecting(InFlight {
            password: keep,
            username: o.username.clone(),
            remember: o.remember,
            click: None,
            seen: false,
            otp: false,
        });
        tracing::info!(event = "password_prompt_connect", profile_id = %o.profile_id);
        vec![PromptEffect::Connect {
            profile_id: o.profile_id,
            password: sent,
        }]
    }

    /// The answer of Keychain check `probe`: `Ok(true)` checks Remember while editing, unless
    /// the user changed it since the open; every other answer, and an older check's, changes
    /// nothing.
    pub fn on_probe(&mut self, probe: ProbeId, result: Result<bool, CredentialError>) {
        if let Some(o) = &mut self.open
            && matches!(o.phase, Phase::Editing)
            && o.probe == probe
            && !o.touched
            && result == Ok(true)
        {
            o.remember = true;
        }
    }

    /// The menu model accepted the dialog's `Connect` as click `click`.
    pub fn on_click_started(&mut self, click: ClickId) {
        if let Some(Open {
            phase: Phase::Connecting(f),
            ..
        }) = &mut self.open
            && f.click.is_none()
        {
            f.click = Some(click);
        }
    }

    /// The menu model refused to start the dialog's `Connect`.
    pub fn on_start_refused(&mut self) -> Vec<PromptEffect> {
        if self.connecting() {
            return self.close(CloseReason::StartRefused);
        }
        Vec::new()
    }

    /// How the `Connect` of click `click` ended on the Agent's side.
    pub fn on_connect_outcome(
        &mut self,
        click: ClickId,
        outcome: ConnectOutcome,
    ) -> Vec<PromptEffect> {
        let Some(Open {
            phase: Phase::Connecting(f),
            ..
        }) = &self.open
        else {
            return Vec::new();
        };
        if f.click != Some(click) {
            return Vec::new();
        }
        match outcome {
            ConnectOutcome::Sent => Vec::new(),
            ConnectOutcome::AlreadyConnected
            | ConnectOutcome::Notice(_)
            | ConnectOutcome::NoPassword
            | ConnectOutcome::Failed
            | ConnectOutcome::AwaitingTrust
            | ConnectOutcome::SignInCancelled => self.close(CloseReason::Outcome),
        }
    }

    /// A Tunnel state from the `Subscribe` stream. See the module table.
    pub fn on_state(&mut self, state: &TunnelState) -> Vec<PromptEffect> {
        let Some(o) = &mut self.open else {
            return Vec::new();
        };
        let p = o.profile_id;
        let f = match &mut o.phase {
            Phase::Editing => {
                return match state {
                    TunnelState::Connecting { .. }
                    | TunnelState::AwaitingOtp { .. }
                    | TunnelState::Connected { .. }
                    | TunnelState::Disconnecting {} => self.close(CloseReason::TunnelBusy),
                    TunnelState::Idle {}
                    | TunnelState::Exited { .. }
                    | TunnelState::Suspended { .. } => Vec::new(),
                };
            }
            Phase::Connecting(f) => f,
        };
        match state {
            TunnelState::Connecting { profile_id } if *profile_id == p => {
                f.seen = true;
                Vec::new()
            }
            TunnelState::AwaitingOtp { profile_id } if *profile_id == p => {
                f.seen = true;
                f.otp = true;
                Vec::new()
            }
            TunnelState::Connected { profile_id, .. } if *profile_id == p => self.connected(),
            TunnelState::Exited {
                profile_id,
                reason: ExitReason::AuthFailed,
                ..
            } if *profile_id == p && f.seen => {
                let cause = if f.otp {
                    Cause::CodeRejected
                } else {
                    Cause::AuthFailed
                };
                self.reopen_failed(cause)
            }
            TunnelState::Idle {} | TunnelState::Exited { .. } | TunnelState::Suspended { .. }
                if !f.seen =>
            {
                Vec::new()
            }
            TunnelState::Exited { profile_id, .. } | TunnelState::Suspended { profile_id, .. }
                if *profile_id == p =>
            {
                self.close(CloseReason::Outcome)
            }
            TunnelState::Idle {} => {
                if f.seen {
                    self.close(CloseReason::Outcome)
                } else {
                    Vec::new()
                }
            }
            TunnelState::Connecting { .. }
            | TunnelState::AwaitingOtp { .. }
            | TunnelState::Connected { .. }
            | TunnelState::Exited { .. }
            | TunnelState::Suspended { .. }
            | TunnelState::Disconnecting {} => self.close(CloseReason::TunnelBusy),
        }
    }

    /// `Connected` of the dialog's own Profile: the one place a `Store` is made.
    fn connected(&mut self) -> Vec<PromptEffect> {
        if !self.connecting() {
            return Vec::new();
        }
        let Some(o) = self.open.take() else {
            return Vec::new();
        };
        let mut effects = Vec::new();
        if let Phase::Connecting(f) = o.phase
            && f.remember
        {
            effects.push(PromptEffect::Store {
                profile_id: o.profile_id,
                username: f.username,
                password: f.password,
            });
        }
        tracing::info!(event = "password_prompt_closed", profile_id = %o.profile_id, reason = CloseReason::Connected.kind());
        effects.push(PromptEffect::Close);
        effects
    }

    /// The Helper could not be reached, or its stream failed.
    pub fn on_helper_down(&mut self) -> Vec<PromptEffect> {
        if self.connecting() {
            return self.close(CloseReason::HelperDown);
        }
        Vec::new()
    }

    /// The Profiles changed (a Settings job's result): a gone Profile closes the dialog; a
    /// renamed one updates the title; while editing, a changed username updates the text (a
    /// `Connect` in flight keeps the username it was sent with).
    pub fn on_profiles(&mut self, list: &[Profile]) -> Vec<PromptEffect> {
        let Some(o) = &mut self.open else {
            return Vec::new();
        };
        let Some(profile) = list.iter().find(|p| p.id() == o.profile_id) else {
            return self.close(CloseReason::ProfileGone);
        };
        o.name = profile.fields().name().clone();
        o.username = profile.fields().username().clone();
        Vec::new()
    }

    /// The dialog's window could not be opened: the dialog closes (nothing is sent or stored),
    /// so the menu it froze is usable again.
    pub fn on_window_failed(&mut self) -> Vec<PromptEffect> {
        self.close(CloseReason::WindowFailed)
    }

    /// The Agent quits: the dialog is dropped, nothing is stored.
    pub fn on_quit(&mut self) {
        let _ = self.close(CloseReason::Quit);
    }

    /// The password field as the renderer gets it: [`Secret::Edit`] only while editing.
    pub fn edit(&mut self) -> Option<Secret<'_>> {
        let o = self.open.as_mut()?;
        Some(match o.phase {
            Phase::Editing => Secret::Edit(&mut o.buffer),
            Phase::Connecting(_) => Secret::Show(&o.buffer),
        })
    }

    /// What the dialog draws, while it is open.
    #[must_use]
    pub fn view(&self) -> Option<PromptView> {
        let o = self.open.as_ref()?;
        let editing = matches!(o.phase, Phase::Editing);
        Some(PromptView {
            title: title_text(o.name.as_str()),
            failed: editing && matches!(o.cause, Cause::AuthFailed | Cause::CodeRejected),
            failed_text: if o.cause == Cause::CodeRejected {
                FAILED_CODE_TEXT
            } else {
                FAILED_TEXT
            },
            body: if editing {
                format!("Password for {}", o.username.as_str())
            } else {
                CONNECTING_TEXT.to_owned()
            },
            error: o.error.map(password_text),
            field: editing,
            remember: o.remember,
            remember_enabled: editing,
            connect: editing && !o.buffer.is_empty(),
            cancel: editing,
            focus: o.focus,
        })
    }
}
