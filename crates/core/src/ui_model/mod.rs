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
//! | a sign-in runs (task 020, [`UiModel::on_sign_in_started`]; any link state) | `Connecting` (static frame) | `Signing in to <name> in your browser…` / `Signing in (unknown Profile) in your browser…` |
//! | `AwaitingOtp` (any reconnect view; task 018) | `Connecting` | `Waiting for code — <name>` / `Waiting for code — unknown Profile` |
//! | reconnect `Waiting` (any link state) | `Reconnecting` | `Reconnecting to <name> (attempt <n>) in <s> s…` |
//! | reconnect `Attempting` (any link state) | `Reconnecting` | `Reconnecting to <name> (attempt <n>)…` |
//! | reconnect `Suspended` (any link state, task 014) | `Disconnected` | `Paused for sleep — <name>` |
//! | reconnect `Offline` (any link state, task 014) | `Reconnecting` | `Waiting for network — <name>` |
//! | `Down` with the Helper missing (task 029) | `Error` | `Install the Helper to connect` ([`INSTALL_HELPER_TEXT`]) |
//! | `Down` | `Error` | `Helper not running` ([`HELPER_DOWN_TEXT`]) |
//! | `Connecting` | `Connecting` (animated) | `Connecting to <name>…` / `Connecting (unknown Profile)…` |
//! | `Connected` | `Connected` | `<name> · <ip> · up 1h 23m` / `Connected (unknown Profile)` |
//! | `Idle`/`Exited`/`Suspended`/`Disconnecting` with the kill switch `Active` (task 032) | `Error` | `Kill switch on — internet blocked` |
//! | `Idle`/`Exited`/`Suspended`/`Disconnecting` with the kill switch `Degraded` (task 032) | `Error` | `Kill switch not applied — traffic may leak` |
//! | `Disconnecting` | `Disconnected` | `Disconnecting…` |
//! | `Suspended` with reconnect `GaveUp` (task 014 r1 F1) | `Error` | `Error: <text> — gave up after <n> attempts` (`1 attempt`) |
//! | `Suspended` with a trusted network, reconnect view none (task 023) | `Disconnected` | `On trusted network — <ssid>` |
//! | `Suspended` otherwise (task 014) | `Disconnected` | `Paused for sleep — <name>` / `Paused for sleep — unknown Profile` |
//! | `Idle`/`Exited` with a notice | `Error` for `Error:` notices, else `Disconnected` | the notice text |
//! | `Idle`/`Exited` with a trusted network, reconnect view none (task 023) | `Disconnected` | `On trusted network — <ssid>` |
//! | `Idle`/`Exited` with reconnect `GaveUp` | `Error` | `Error: <text> — gave up after <n> attempts` (`1 attempt`) |
//! | `Idle`/`Exited` with a last exit reason | `Error` | `Error: <reason text>` |
//! | `Idle`/`Exited` otherwise | `Disconnected` | `Disconnected` |
//!
//! `Turn Off Kill Switch` ([`MenuId::KillSwitchOff`], task 032) follows the status line while
//! the link is `Up` with a state other than `Connected` and the kill switch ([`UiModel::on_kill_switch`])
//! is `Active` or `Degraded`; it is enabled unless a Quit waits; its click gives
//! [`Effect::KillSwitchOff`], plus [`Effect::CancelReconnect`] while the Reconnect policy is
//! `Waiting`, `Offline` or `Attempting`. `HelperDown` resets the kill switch to `Inactive`.
//!
//! The popover's status card (task 043, [`View::card`]): `title` by the icon kind
//! ([`card_title`]); `fields` = Profile, IP and uptime, the three parts of the `Connected` row's
//! status line, only on that row with a listed Profile; `marked` = the active Profile (`Up`
//! while `Connected`, `Busy` while `Connecting`, `AwaitingOtp` or `Disconnecting`), else the
//! Reconnect policy's Profile while `Waiting`, `Offline` or `Attempting` (`Busy`). The switch,
//! first matching row: a checked Profile item (on, that item); the `Disconnect` item (on); the
//! reconnecting Profile's `Cancel reconnect` item (on); `Cancel sign-in` (on); the listed
//! Default Profile's item (off); otherwise off with no target and disabled. Its `enabled` is
//! its item's, and a flip is that item's click. Task 045.02: the switch's verb is `Cancel` on
//! the reconnecting row, `Disconnect` on the other on rows, `Connect` off; `traffic` is the
//! counter's totals while `Connected` of a listed Profile with a reading; while `Waiting` or
//! `Attempting` the subtitle is `Reconnecting… attempt <n> · next try in <s> s` (or `· trying
//! now` once the deadline passed or while attempting) and its AccessKit label `Reconnecting…
//! attempt <n>`; on a Failed card (closed list, [`UiModel::failure`]) `action` replaces the
//! switch: `Install Helper…` (Helper missing; the `helper_action` item), `Edit Profile…` (auth
//! rejected; [`MenuId::EditProfile`], enabled unless a Quit waits), `Review fingerprint…`
//! (certificate mismatch or untrusted; the Profile's item click), `Try again` (any other
//! reason; the Profile's item click), and `Try again` disabled with no target when the Profile
//! is not listed.
//!
//! A Profile is active only when its id equals the Tunnel state's id (`Connecting`,
//! `AwaitingOtp`, `Connected`; for `Disconnecting`, which carries no id, the last active id); never by name.
//!
//! The global hotkey (task 024). [`UiModel::on_hotkey`] runs the toggle rule
//! ([`crate::hotkey::toggle`]) over the model's own state (the Default Profile resolved against
//! the listed Profiles, the link, the Reconnect policy's view, the running sign-in) and runs the
//! action as the click of its menu item: `Connect(d)` and `CancelReconnect(p)` → the item of
//! that Profile, `Disconnect(a)` → `a`'s item (or `Disconnect` when `a` is not listed),
//! `CancelSignIn` → `Cancel sign-in`. So a press does what that click does, and nothing while
//! that item is disabled (Connect and Disconnect while a click is pending, the password prompt
//! or the trust flow is open, or a Quit waits; `Cancel reconnect` while a click is pending or a
//! Quit waits; `Cancel sign-in` while a Quit waits). The one-time code dialog disables nothing.
//! `NoDefault` shows the disabled `hotkey_note` item ([`MenuId::HotkeyNote`],
//! `No default Profile`) after the status, traffic and save-note items for 5 s
//! ([`HOTKEY_NOTE_FOR`]); its end is one of [`UiModel::next_deadline`]'s instants.
//! [`UiModel::set_hotkey`] sets the stored shortcut; [`View::hint`] names the Default Profile's
//! item and the shortcut while both are set and the Default Profile is listed.
//!
//! Profile items: all disabled while `Starting`, `Down`, a click is pending, a Quit waits, or the
//! password prompt is open (task 012), or the trust flow is open (task 013,
//! [`UiModel::set_trust_busy`]), or, for an item that would connect, the Helper is missing or
//! outdated or an install, update or removal runs (task 029, [`UiModel::connect_allowed`]);
//! while a Tunnel is connecting, connected or disconnecting only the active one is enabled, with
//! a checkmark and the label `Disconnect <name>`; otherwise all are enabled. A click is checked
//! against the current view: a disabled or absent item does nothing.
//!
//! The Reconnect policy (task 010) reaches the model as [`UiModel::on_reconnect`]; `<s>` is the
//! time left until the attempt, rounded up to whole seconds. While the Reconnect policy is
//! `Waiting`, `Offline` or `Attempting`, the reconnecting Profile's item reads `Cancel reconnect <name>`
//! (unchecked; enabled unless a click is pending or a Quit waits; click → `CancelReconnect`,
//! then, while the Tunnel state is `Connecting`, `AwaitingOtp` or `Connected` of that same
//! Profile (no other state, no other Profile's Tunnel), the menu's `Disconnect` of it (a
//! pending click); the click also clears the last exit reason, which a re-sent `Exited` of the
//! same `(Profile, at)` does not restore; task 045.02);
//! other Profiles are enabled while `Waiting` or `Offline` (by the rule above), disabled while `Attempting`.
//!
//! The click in flight (Guard 3). A Profile or `Disconnect` click records a [`Pending`] with a
//! fresh [`ClickId`]; its effect carries that id and the worker sends it back with the click's
//! result (`connect_task` sends exactly one [`ConnectOutcome`], `disconnect_task` exactly one
//! `DisconnectDone`). A `Sent` or a `DisconnectDone` ends the click only together with a fresh
//! state of the click's own Tunnel, from this closed list:
//!
//! | click | fresh states (can never be the state the click started from) |
//! | --- | --- |
//! | Connect of `p` | `Connecting` of `p`, `AwaitingOtp` of `p`, `Connected` of `p` |
//! | Disconnect of `a` | `Idle`, `Exited` of `a` |
//!
//! A Connect is enabled only while the state is `Idle` or `Exited`, and a Disconnect only while
//! it is `Connecting`, `Connected` or `Disconnecting` (the view rule above). So a re-sent state,
//! a resubscription's first event equal to the start state, another Profile's state, `Idle` or
//! `Exited` for a Connect, and `Connecting`/`Connected`/`Disconnecting` for a Disconnect are
//! never fresh. The pending click changes only by this closed table; every other message leaves
//! it as it is:
//!
//! | pending | message | next |
//! | --- | --- | --- |
//! | `Connect(p)` | its own outcome `AlreadyConnected`, `Notice`, `NoPassword`, `Failed`, `AwaitingTrust` | none |
//! | `Connect(p)` | its own outcome `Sent`, after a fresh state | none |
//! | `Connect(p)` | its own outcome `Sent`, before one | `Started(p)` |
//! | `Connect(p)` | a fresh state | `Connect(p)`, noted as fresh |
//! | `Started(p)` | a fresh state, `HelperDown` | none |
//! | `Disconnect(a)` | its own `DisconnectDone`, after a fresh state | none |
//! | `Disconnect(a)` | its own `DisconnectDone`, before one | `Stopping(a)` |
//! | `Disconnect(a)` | a fresh state | `Disconnect(a)`, noted as fresh |
//! | `Stopping(a)` | a fresh state, `HelperDown` | none |
//!
//! If a lost update (`Lagged`) hides every fresh state, the Profile items stay disabled until
//! the next fresh state or `HelperDown`.
//!
//! The Default Profile (task 022, [`UiModel::set_default`]): the item whose id equals it writes
//! the name as `★ <name>` ([`text::DEFAULT_MARK`]) in each label form (`★ Work`,
//! `Disconnect ★ Work`, `Cancel reconnect ★ Work`); an id that names no listed Profile marks
//! nothing. The status line is unchanged. `View::profiles` carries, per listed Profile, its plain
//! label (`shown`, no `★`), the Default flag and the `host · user` line (task 045.01); the
//! active row's `shown` is the plain name and its `trailing` is `Disconnect` (task 045.04).
//! [`UiModel::on_launch_connect`] is the launch connect's way in: it is the click of the Profile's item (so it sets task 012's user attempt), taken
//! only while the link is `Up` with `Idle`, `Exited` or `Suspended`, the Reconnect policy's view
//! is none or `GaveUp`, and the item is enabled (no click pending, no Quit wait, no password
//! prompt open); in every other case it returns no effect. [`UiModel::on_trusted_disconnect`]
//! (task 023) is the menu's `Disconnect` of the active Tunnel, taken whatever the Reconnect
//! policy's view (a Tunnel a reconnect attempt started is ended too), or a [`TrustedSkip`]
//! reason: no active Tunnel, or the reason the Profile items are disabled.
//!
//! The SSO sign-in (task 020). [`UiModel::on_sign_in_started`] marks the pending `Connect(p)`
//! of that click id as signing in (any other click id, or no pending `Connect`, changes
//! nothing); the click's own outcome (any) ends it. While it runs, the `Cancel sign-in` item
//! ([`MenuId::CancelSignIn`]) follows the status line, enabled unless a Quit waits; its click
//! gives [`Effect::CancelSignIn`] with the click id. The Profile items stay disabled (the click
//! is pending), so a second click starts nothing.
//!
//! The Helper install model (task 029, [`crate::helper_setup`]): [`UiModel::on_helper_check`]
//! sets the health, [`UiModel::on_helper_request`] (Settings) and the `helper_action` click
//! (tray: `Install` while missing, `Update` while outdated) start an op through its request
//! table, [`UiModel::on_helper_done`] ends it. The status line follows with `helper_action`
//! (`Install Helper…`, `Update Helper…`, or the running op's text, disabled) and `helper_note`
//! (`Helper install failed (exit <n>)` / `Helper removal failed (exit <n>)`, disabled).
//!
//! The traffic counter line (task 027). [`UiModel::set_traffic`] takes the session tracker's
//! counter; while the link is `Up(Connected)` and that counter is `Some`, a disabled `Traffic`
//! item ([`MenuId::Traffic`]) follows the status line with `↓ <in>  ↑ <out>`
//! (`traffic::traffic_text`), or `—` before a reading or when the last one found no interface.
//! [`View::same_structure`] treats a change of its label like a status change.
//!
//! The password prompt (task 012). [`Effect::AskPassword`] has exactly three sources:
//!
//! 1. the outcome `NoPassword` of the pending menu `Connect` of `p` → `AskPassword(p, NoPassword)`;
//! 2. `Exited{p, AuthFailed}` after `Connecting{p}` of a menu `Connect` of `p` (the user attempt)
//!    → `AskPassword(p, AuthFailed)`;
//! 3. a Reconnect view `GaveUp{AuthFailed}` that differs from the previous view, while the state
//!    is `Exited{p, AuthFailed}` → `AskPassword(p, AuthFailed)`; any other state → none (logged
//!    `password_prompt_skipped`).
//!
//! Sources 2 and 3 skip a Profile whose [`ProfileEntry::auth`] is `Sso` (logged
//! `password_prompt_skipped`, reason `sso`; task 020): no password is asked for an SSO Profile.
//! Source 1 never happens for one (its Connect reads no password).
//!
//! The user attempt is set by a menu `Connect` click only (the prompt's own `Connect`, through
//! [`UiModel::begin_prompt_connect`], is followed by the prompt itself). It is cleared by
//! (closed list): `Connected` of any Profile; `Connecting` of another Profile; `Exited` of its
//! Profile, `Idle` or `Suspended` of any Profile (task 014) after its `Connecting` or
//! `AwaitingOtp` (an `Exited` / `Idle` / `Suspended` before it is the start state re-sent and is
//! ignored); `Exited` of another Profile; `Disconnecting`; a `Disconnect` click; its click's
//! outcome other than `Sent`. A `Suspended` never asks for the password.
//!
//! Task 018: each `AskPassword(p, AuthFailed)` of sources 2 and 3 is `AskPassword(p,
//! CodeRejected)` instead when an `AwaitingOtp{p}` arrived since the last menu or prompt
//! `Connect` and the last `Connected` (the gateway asked a code in that run). The code dialog's
//! `Cancel` is [`UiModel::otp_cancel`]: one [`Effect::CancelOtp`] with a fresh click id that is
//! not a pending click.
//!
//! While the prompt is open ([`UiModel::set_prompt_open`]) every Profile item that would
//! connect or disconnect and the `Disconnect` item are disabled. A password the prompt could not
//! store shows the disabled `note` item after the status line ([`save_note_text`]) until the next
//! Profile or `Disconnect` click or a Tunnel state other than `Connected` of its Profile.

pub mod action;
mod cli;
pub mod text;
pub mod view;

#[cfg(test)]
mod card_detail_tests;
#[cfg(test)]
mod card_tests;
#[cfg(test)]
mod cli_tests;
#[cfg(test)]
mod default_tests;
#[cfg(test)]
mod helper_tests;
#[cfg(test)]
mod hotkey_tests;
#[cfg(test)]
mod kill_switch_tests;
#[cfg(test)]
mod prompt_tests;
#[cfg(test)]
mod reconnect_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod traffic_tests;
#[cfg(test)]
mod trusted_tests;

use std::time::{Duration, Instant};

pub use action::MenuId;
pub use cli::{CliConnect, CliDisconnect};
pub use text::{
    HELPER_DOWN_TEXT, INSTALL_HELPER_TEXT, Notice, anchor, reason_text, save_note_text, uptime_text,
};
pub use view::{
    AnimFrame, Card, CardAction, CardField, Dot, EmptyKind, FailureKind, IconKind, ItemSpec,
    ProfileInfo, Switch, SwitchVerb, View, card_title,
};

use crate::credentials::CredentialError;
use crate::helper_setup::{
    HelperHealth, HelperOp, HelperRowView, HelperSetup, InstallOutcome, SetupEffect,
};
use crate::hotkey::{PolicyPhase, Shortcut, ToggleAction, ToggleInput, TunnelPhase, toggle};
use crate::ipc::{ExitReason, TunnelState};
use crate::killswitch::KillSwitchStatus;
use crate::profile::{Auth, Profile, ProfileId, ProfileName, ServerUrl, Username};
use crate::reconnect::{GiveUpReason, ReconnectView};
use crate::traffic::CounterLine;
use crate::trust::Ssid;

/// How long after start the tray item appears when the Helper has not answered yet (task
/// 043.01: 800 ms, so a Helper that never answers still leaves the item due under 1 s after the
/// controller starts).
pub const TRAY_DEADLINE: Duration = Duration::from_millis(800);
/// How long `Disconnect and Quit` waits for `Idle` or `Exited`.
pub const QUIT_WAIT: Duration = Duration::from_secs(20);
/// The connecting icon's frame step.
pub const ANIM_STEP: Duration = Duration::from_millis(500);
/// The uptime text's step.
pub const UPTIME_STEP: Duration = Duration::from_secs(60);
/// The reconnect countdown's step.
pub const COUNTDOWN_STEP: Duration = Duration::from_secs(1);
/// How long the `No default Profile` note of a hotkey press stays (task 024).
pub const HOTKEY_NOTE_FOR: Duration = Duration::from_secs(5);
/// The hotkey note's text (task 024).
pub const NO_DEFAULT_PROFILE: &str = "No default Profile";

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
    /// How it signs in (task 020).
    pub auth: Auth,
    /// Its server and username, for the popover row's second line (task 045.01); `None` only
    /// in test fixtures (`ProfileEntry::of` always fills it).
    pub address: Option<ProfileAddress>,
}

/// A Profile's server and username as its popover row shows them (task 045.01). Both types
/// print `<redacted>` in `Debug`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileAddress {
    /// The server URL.
    pub server: ServerUrl,
    /// The username.
    pub username: Username,
}

impl ProfileEntry {
    /// The entry of `profile`.
    #[must_use]
    pub fn of(profile: &Profile) -> Self {
        Self {
            id: profile.id(),
            name: profile.fields().name().clone(),
            auth: profile.fields().auth(),
            address: Some(ProfileAddress {
                server: profile.fields().server_url().clone(),
                username: profile.fields().username().clone(),
            }),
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

/// A user click whose result has not arrived yet (closed list; see the module docs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pending {
    /// A Connect of this Profile whose task has not sent its outcome.
    Connect(ProfileId),
    /// The Helper accepted the Connect of this Profile; no fresh state of it has arrived yet.
    Started(ProfileId),
    /// A Disconnect of this Profile's Tunnel whose command has not returned.
    Disconnect(ProfileId),
    /// The Disconnect command of this Profile's Tunnel returned; no fresh state of it has
    /// arrived yet.
    Stopping(ProfileId),
}

/// The id of one click's effect, sent back with its result. Only [`UiModel`] makes one (each
/// new id is one more than the last), so a result is matched to the click that caused it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClickId(u64);

impl ClickId {
    /// A click id for tests of other modules (only [`UiModel`] makes them otherwise).
    #[cfg(test)]
    pub(crate) const fn for_test(n: u64) -> Self {
        Self(n)
    }
}

/// Why the password prompt opens (closed list; task 012).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// No password is stored for the Profile.
    NoPassword,
    /// The gateway rejected the password.
    AuthFailed,
    /// The gateway rejected the password or the one-time code of a run that asked a code
    /// (task 018).
    CodeRejected,
}

impl Cause {
    /// The kind, for logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::NoPassword => "no_password",
            Self::AuthFailed => "auth_failed",
            Self::CodeRejected => "code_rejected",
        }
    }
}

/// How the Keychain `set` of the prompt's password ended (closed list; task 012).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveOutcome {
    /// The item was written.
    Stored,
    /// Nothing was written: the Profile is gone or its username changed.
    Skipped,
    /// The store answered this error.
    Failed(CredentialError),
}

impl SaveOutcome {
    /// The kind, for logs.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Stored => "stored",
            Self::Skipped => "skipped",
            Self::Failed(_) => "failed",
        }
    }
}

/// A menu `Connect` whose Tunnel has not ended yet (trigger 2 of the module docs).
#[derive(Debug, Clone, Copy)]
struct UserAttempt {
    profile: ProfileId,
    connecting_seen: bool,
}

/// The click in flight: what it is, its id, and whether a fresh state of its Tunnel arrived.
#[derive(Debug, Clone, Copy)]
struct InFlight {
    what: Pending,
    click: ClickId,
    fresh: bool,
}

/// `true` when `state` is a fresh state of `what`'s Tunnel (the module docs' closed list). Every
/// other state, and every state for a pending value not listed, is not fresh.
fn is_fresh(what: Pending, state: &TunnelState) -> bool {
    match (what, state) {
        (
            Pending::Connect(p) | Pending::Started(p),
            TunnelState::Connecting { profile_id }
            | TunnelState::AwaitingOtp { profile_id }
            | TunnelState::Connected { profile_id, .. },
        ) => *profile_id == p,
        (Pending::Disconnect(_) | Pending::Stopping(_), TunnelState::Idle {}) => true,
        (Pending::Disconnect(a) | Pending::Stopping(a), TunnelState::Exited { profile_id, .. }) => {
            *profile_id == a
        }
        _ => false,
    }
}

/// Why the trusted Disconnect (task 023) did nothing, or why the Profile items are disabled
/// ([`UiModel::frozen_by`]): a closed list, logged by its [`TrustedSkip::kind`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrustedSkip {
    /// No Tunnel is connecting, connected or disconnecting.
    NoTunnel,
    /// The link to the Helper is `Starting` or `Down`.
    LinkDown,
    /// `Disconnect and Quit` waits for its Disconnect.
    QuitWaiting,
    /// A menu click is in flight.
    ClickPending,
    /// The password prompt is open (task 012).
    PromptOpen,
    /// The trust flow is open (task 013).
    TrustBusy,
}

impl TrustedSkip {
    /// The log tag: `no_tunnel`, `link_down`, `quit_waiting`, `click_pending`, `prompt_open`,
    /// `trust_busy`.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::NoTunnel => "no_tunnel",
            Self::LinkDown => "link_down",
            Self::QuitWaiting => "quit_waiting",
            Self::ClickPending => "click_pending",
            Self::PromptOpen => "prompt_open",
            Self::TrustBusy => "trust_busy",
        }
    }
}

/// What the caller does after a message (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Start a user Connect of this Profile; its outcome carries the id.
    Connect(ProfileId, ClickId),
    /// Send `Disconnect` (and the keeper's `UserDisconnect` for this Profile); its
    /// `DisconnectDone` carries the id.
    Disconnect(ProfileId, ClickId),
    /// Open the log folder.
    OpenLogs,
    /// Ask the Quit question.
    AskQuit,
    /// Open the Settings window, or focus it when it is open (task 011).
    OpenSettings,
    /// Open (or show) the Settings window and select this Profile (task 045.02: the Failed
    /// card's `Edit Profile…`).
    EditProfile(ProfileId),
    /// Open the popover, as a click on the menu-bar item does (task 037: a second launch's
    /// `Activate { Menu }`).
    ShowMenu,
    /// Leave with this exit status.
    Exit(u8),
    /// Log that `Disconnect and Quit` stopped waiting.
    WarnQuitTimeout,
    /// Cancel the Reconnect policy of this Profile (task 010); nothing is deleted or sent.
    CancelReconnect(ProfileId),
    /// Open the password prompt for this Profile (task 012; the three sources in the module
    /// docs).
    AskPassword(ProfileId, Cause),
    /// The code dialog was cancelled (task 018): send `Disconnect`; its `DisconnectDone`
    /// carries the id, which is not a pending click.
    CancelOtp(ProfileId, ClickId),
    /// `Cancel sign-in` (task 020): stop the sign-in of this click; nothing is sent.
    CancelSignIn(ClickId),
    /// `Turn Off Kill Switch` (task 032): send `KillSwitchOff` off the UI thread.
    KillSwitchOff,
    /// An `ocui disconnect` (task 036): close the password prompt (as its `Cancel`), the code
    /// dialog and the trust flow, storing and sending nothing.
    CloseUserPrompts,
    /// Run this Helper op on a worker (task 029).
    HelperOp(HelperOp),
    /// Check the Helper again (task 029).
    CheckHelper,
    /// End the Helper subscription's backoff wait early (task 029).
    NudgeLink,
    /// The uninstall script succeeded (task 029.01): quit, then remove the app's data when
    /// asked, unregister the login item and move the app to the Trash.
    FinishUninstall,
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
    /// The Keychain holds no password for the Profile; nothing was started (task 012: the
    /// password prompt opens).
    NoPassword,
    /// The command failed; the link state decides what is shown.
    Failed,
    /// The fingerprint probe read a pin: the trust dialog asks the user; nothing is shown
    /// (task 013).
    AwaitingTrust,
    /// The user cancelled the SSO sign-in (or the Agent quit during it); nothing was sent and
    /// nothing is shown (task 020).
    SignInCancelled,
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
    pending: Option<InFlight>,
    next_click: u64,
    anchor: Option<(ProfileId, u64, Instant)>,
    anim_start: Option<Instant>,
    quitting: Option<Instant>,
    started_at: Instant,
    reconnect: Option<ReconnectView>,
    default: Option<ProfileId>,
    trust_busy: bool,
    attempt: Option<UserAttempt>,
    prompt_open: Option<ProfileId>,
    note: Option<(ProfileId, CredentialError)>,
    otp_seen: Option<ProfileId>,
    signing_in: Option<(ProfileId, ClickId)>,
    trusted: Option<Ssid>,
    kill_switch: KillSwitchStatus,
    traffic: Option<CounterLine>,
    hotkey: Option<Shortcut>,
    hotkey_note: Option<Instant>,
    helper: HelperSetup,
    last_connected: Option<(ProfileId, Instant)>,
    dismissed: Option<(ProfileId, u64)>,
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
            next_click: 0,
            anchor: None,
            anim_start: None,
            quitting: None,
            started_at,
            reconnect: None,
            default: None,
            trust_busy: false,
            attempt: None,
            prompt_open: None,
            note: None,
            otp_seen: None,
            signing_in: None,
            trusted: None,
            kill_switch: KillSwitchStatus::Inactive,
            traffic: None,
            hotkey: None,
            hotkey_note: None,
            helper: HelperSetup::new(),
            last_connected: None,
            dismissed: None,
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

    /// Sets the trusted network the Mac is on (task 023; `None` when not on one).
    pub fn set_trusted(&mut self, trusted: Option<Ssid>) {
        self.trusted = trusted;
    }

    /// The trusted Disconnect (task 023): the menu's `Disconnect` of the active Tunnel
    /// (`Connecting`, `AwaitingOtp`, `Connected` or `Disconnecting`), recorded as a pending
    /// click like the item's own click; the caller sends `Effect::Disconnect` with the returned
    /// id. The Reconnect policy's view is not checked: while trusted the policy is `Idle`, so a
    /// view that names the active Profile is the stale view of the attempt that started this
    /// Tunnel, and that Tunnel is ended too. Refused, by this closed order, with
    /// [`TrustedSkip`]: no active Tunnel → `NoTunnel`; else the first reason
    /// [`UiModel::frozen_by`] gives (the same rule that disables the Profile items).
    ///
    /// # Errors
    ///
    /// The [`TrustedSkip`] reason when nothing is disconnected.
    pub fn on_trusted_disconnect(&mut self) -> Result<(ProfileId, ClickId), TrustedSkip> {
        let a = self.active_profile().ok_or(TrustedSkip::NoTunnel)?;
        if let Some(why) = self.frozen_by() {
            return Err(why);
        }
        let click = self.start_click(Pending::Disconnect(a));
        self.attempt = None;
        self.note = None;
        Ok((a, click))
    }

    /// Why the Profile items and `Disconnect` are disabled, by this closed order: the link is
    /// `Starting` or `Down`, a Quit waits, a click is pending, the password prompt is open, the
    /// trust flow is open; `None` when none holds. [`UiModel::view`] disables by it.
    #[must_use]
    pub const fn frozen_by(&self) -> Option<TrustedSkip> {
        if matches!(self.link, Link::Starting | Link::Down) {
            Some(TrustedSkip::LinkDown)
        } else if self.quitting.is_some() {
            Some(TrustedSkip::QuitWaiting)
        } else if self.pending.is_some() {
            Some(TrustedSkip::ClickPending)
        } else if self.prompt_open.is_some() {
            Some(TrustedSkip::PromptOpen)
        } else if self.trust_busy {
            Some(TrustedSkip::TrustBusy)
        } else {
            None
        }
    }

    /// Sets the Default Profile the items mark with `★` (task 022).
    pub const fn set_default(&mut self, default: Option<ProfileId>) {
        self.default = default;
    }

    /// The stored toggle shortcut (task 024): the menu shows it as the Default Profile's
    /// key-equivalent hint ([`View::hint`]).
    pub const fn set_hotkey(&mut self, hotkey: Option<Shortcut>) {
        self.hotkey = hotkey;
    }

    /// The Default Profile when it names a listed Profile.
    fn resolved_default(&self) -> Option<ProfileId> {
        self.default
            .filter(|d| self.profiles.iter().any(|p| p.id == *d))
    }

    /// One accepted hotkey press (task 024): the toggle rule over this model's state
    /// ([`crate::hotkey::toggle`]), run as the menu click the matching item would get, so it
    /// does what that click does and nothing while that item is disabled. `NoDefault` shows the
    /// `No default Profile` note until `now + 5 s`. Returns the action and its effects.
    pub fn on_hotkey(&mut self, now: Instant) -> (ToggleAction, Vec<Effect>) {
        let action = toggle(ToggleInput {
            default: self.resolved_default(),
            tunnel: TunnelPhase::of(&self.link),
            policy: PolicyPhase::of(self.reconnect),
            signing_in: self.signing_in.is_some(),
        });
        let effects = match action {
            ToggleAction::NoDefault => {
                self.hotkey_note = Some(now + HOTKEY_NOTE_FOR);
                Vec::new()
            }
            ToggleAction::CancelSignIn => self.on_click(MenuId::CancelSignIn, now),
            ToggleAction::CancelReconnect(p) | ToggleAction::Connect(p) => {
                self.on_click(MenuId::Profile(p), now)
            }
            ToggleAction::Disconnect(a) if self.name(a).is_some() => {
                self.on_click(MenuId::Profile(a), now)
            }
            ToggleAction::Disconnect(_) => self.on_click(MenuId::Disconnect, now),
            ToggleAction::Nothing(_) => Vec::new(),
        };
        (action, effects)
    }

    /// The launch connect of Profile `p` (task 022): the click of its item, only while the link
    /// is `Up` with `Idle`, `Exited` or `Suspended` and the Reconnect policy's view is none or
    /// `GaveUp`; no effect otherwise (module docs).
    pub fn on_launch_connect(&mut self, p: ProfileId, now: Instant) -> Vec<Effect> {
        let idle = matches!(
            self.link,
            Link::Up(
                TunnelState::Idle {} | TunnelState::Exited { .. } | TunnelState::Suspended { .. }
            )
        );
        let policy_quiet = matches!(self.reconnect, None | Some(ReconnectView::GaveUp { .. }));
        if !idle || !policy_quiet {
            return Vec::new();
        }
        self.on_click(MenuId::Profile(p), now)
    }

    /// The link.
    #[must_use]
    pub const fn link(&self) -> &Link {
        &self.link
    }

    /// The Reconnect policy's view, as the driver last reported it (task 010). A new view
    /// `GaveUp{AuthFailed}` asks for the password of the Profile of the current
    /// `Exited{p, AuthFailed}` state (source 3 of the module docs).
    pub fn on_reconnect(&mut self, view: Option<ReconnectView>) -> Vec<Effect> {
        let changed = view != self.reconnect;
        self.reconnect = view;
        let auth_give_up = matches!(
            view,
            Some(ReconnectView::GaveUp {
                reason: GiveUpReason::AuthFailed,
                ..
            })
        );
        if !(changed && auth_give_up) {
            return Vec::new();
        }
        if let Some(TunnelState::Exited {
            profile_id,
            reason: ExitReason::AuthFailed,
            ..
        }) = self.state()
        {
            if self.is_sso(*profile_id) {
                tracing::info!(event = "password_prompt_skipped", profile_id = %profile_id, reason = "sso");
                return Vec::new();
            }
            return vec![Effect::AskPassword(
                *profile_id,
                self.auth_cause(*profile_id),
            )];
        }
        tracing::warn!(
            event = "password_prompt_skipped",
            reason = "state_not_auth_exit"
        );
        Vec::new()
    }

    /// Whether the password prompt is open, and for which Profile (task 012).
    pub const fn set_prompt_open(&mut self, open: Option<ProfileId>) {
        self.prompt_open = open;
    }

    /// Starts the password prompt's `Connect` of `p` as a click (task 012): `Some(id)` when a
    /// menu `Connect` of `p` would be allowed now (link up with `Idle`, `Exited` or `Suspended`
    /// (task 014), no click in flight, no Quit wait, the Reconnect policy not attempting, `p`
    /// known, and the Helper neither missing nor outdated nor being installed, updated or
    /// removed ([`UiModel::connect_allowed`], task 029)); `None` otherwise. It records the pending click only, not a user attempt.
    pub fn begin_prompt_connect(&mut self, p: ProfileId) -> Option<ClickId> {
        let allowed = self.quitting.is_none()
            && self.pending.is_none()
            && matches!(
                self.state(),
                Some(
                    TunnelState::Idle {}
                        | TunnelState::Exited { .. }
                        | TunnelState::Suspended { .. }
                )
            )
            && !self
                .reconnecting()
                .is_some_and(|(_, attempting)| attempting)
            && self.name(p).is_some()
            && self.connect_allowed();
        if !allowed {
            return None;
        }
        self.last_error = None;
        self.notice = None;
        self.note = None;
        self.otp_seen = None;
        Some(self.start_click(Pending::Connect(p)))
    }

    /// How the Keychain `set` of the prompt's password for `p` ended (task 012): a failure
    /// shows the note; `Stored` and `Skipped` show none.
    pub const fn on_password_saved(&mut self, p: ProfileId, outcome: SaveOutcome) {
        self.note = match outcome {
            SaveOutcome::Failed(e) => Some((p, e)),
            SaveOutcome::Stored | SaveOutcome::Skipped => None,
        };
    }

    /// `true` when `p` is a listed Profile whose `auth` is `Sso` (task 020).
    fn is_sso(&self, p: ProfileId) -> bool {
        self.profiles
            .iter()
            .any(|e| e.id == p && e.auth == Auth::Sso)
    }

    /// The sign-in of click `click` started (task 020): marks it while that click is the
    /// pending `Connect`; any other click changes nothing.
    pub fn on_sign_in_started(&mut self, click: ClickId) {
        if let Some(InFlight {
            what: Pending::Connect(p),
            click: c,
            ..
        }) = self.pending
            && c == click
        {
            self.signing_in = Some((p, click));
        }
    }

    /// The session tracker's counter (task 027): `None` without an open session. The `Traffic`
    /// line is shown only while the link is `Up(Connected)` and this is `Some`.
    pub const fn set_traffic(&mut self, traffic: Option<CounterLine>) {
        self.traffic = traffic;
    }

    /// The Profile whose sign-in runs (task 020).
    #[must_use]
    pub fn signing_in(&self) -> Option<ProfileId> {
        self.signing_in.map(|(p, _)| p)
    }

    /// `CodeRejected` when the run of `p` asked a code (task 018), else `AuthFailed`.
    fn auth_cause(&self, p: ProfileId) -> Cause {
        if self.otp_seen == Some(p) {
            Cause::CodeRejected
        } else {
            Cause::AuthFailed
        }
    }

    /// The code dialog of `p` was cancelled (task 018): `CancelOtp(p, fresh id)`; the user
    /// attempt ends.
    pub fn otp_cancel(&mut self, p: ProfileId) -> Vec<Effect> {
        self.attempt = None;
        vec![Effect::CancelOtp(p, self.click_id())]
    }

    /// The user attempt's row of the module docs for a Tunnel state.
    fn attempt_on_state(&mut self, state: &TunnelState) -> Vec<Effect> {
        let Some(a) = &mut self.attempt else {
            return Vec::new();
        };
        let p = a.profile;
        match state {
            TunnelState::Connecting { profile_id } | TunnelState::AwaitingOtp { profile_id }
                if *profile_id == p =>
            {
                a.connecting_seen = true;
                Vec::new()
            }
            TunnelState::Exited {
                profile_id,
                reason: ExitReason::AuthFailed,
                ..
            } if *profile_id == p && a.connecting_seen => {
                self.attempt = None;
                if self.is_sso(p) {
                    tracing::info!(event = "password_prompt_skipped", profile_id = %p, reason = "sso");
                    return Vec::new();
                }
                let cause = if self.otp_seen == Some(p) {
                    Cause::CodeRejected
                } else {
                    Cause::AuthFailed
                };
                vec![Effect::AskPassword(p, cause)]
            }
            TunnelState::Exited { profile_id, .. } if *profile_id == p => {
                if a.connecting_seen {
                    self.attempt = None;
                }
                Vec::new()
            }
            TunnelState::Idle {} | TunnelState::Suspended { .. } => {
                if a.connecting_seen {
                    self.attempt = None;
                }
                Vec::new()
            }
            TunnelState::Connecting { .. }
            | TunnelState::AwaitingOtp { .. }
            | TunnelState::Connected { .. }
            | TunnelState::Exited { .. }
            | TunnelState::Disconnecting {} => {
                self.attempt = None;
                Vec::new()
            }
        }
    }

    /// The Profile the Reconnect policy is waiting for or attempting, and whether it is
    /// attempting.
    const fn reconnecting(&self) -> Option<(ProfileId, bool)> {
        match self.reconnect {
            Some(
                ReconnectView::Waiting { profile_id, .. }
                | ReconnectView::Offline { profile_id, .. },
            ) => Some((profile_id, false)),
            Some(ReconnectView::Attempting { profile_id, .. }) => Some((profile_id, true)),
            Some(ReconnectView::Suspended { .. } | ReconnectView::GaveUp { .. }) | None => None,
        }
    }

    /// The click of the reconnecting Profile `p`'s `Cancel reconnect` item (task 045.02, the
    /// card's `Cancel`): `CancelReconnect(p)`, then the menu's `Disconnect` of `p` while the
    /// Tunnel state is `Connecting`, `AwaitingOtp` or `Connected` of `p` (no other state, no
    /// other Profile's Tunnel). It clears the last exit reason; a re-sent `Exited` of the same
    /// `(Profile, at)` does not restore it.
    fn cancel_click(&mut self, p: ProfileId) -> Vec<Effect> {
        let mut fx = vec![Effect::CancelReconnect(p)];
        self.last_error = None;
        self.dismissed = match self.state() {
            Some(TunnelState::Exited { profile_id, at, .. }) => Some((*profile_id, *at)),
            _ => None,
        };
        if self.tunnel_up() && self.active() == Some(p) {
            let click = self.start_click(Pending::Disconnect(p));
            self.attempt = None;
            self.note = None;
            fx.push(Effect::Disconnect(p, click));
        }
        fx
    }

    /// Why the card is Failed, and its Profile (task 045.02, closed list, first matching row;
    /// the precedence of the status table): `Starting`, a sign-in, `AwaitingOtp` or a reconnect
    /// view `Waiting`/`Attempting`/`Suspended`/`Offline` → `None`; `Down` with the Helper
    /// missing → `HelperMissing`; `Down` otherwise → `None`; the kill switch rows → `None`;
    /// `Suspended{p}` with `GaveUp` → its reason's kind; `Idle`/`Exited` with a notice, or with
    /// a Trusted network and no reconnect view → `None`; `Idle`/`Exited` with `GaveUp` or a
    /// last exit reason → its kind, with the `Exited` state's Profile (`Idle`: the last active
    /// one); every other state → `None`.
    #[must_use]
    pub fn failure(&self) -> Option<(FailureKind, Option<ProfileId>)> {
        if self.signing_in.is_some() {
            return None;
        }
        match self.reconnect {
            Some(
                ReconnectView::Waiting { .. }
                | ReconnectView::Attempting { .. }
                | ReconnectView::Suspended { .. }
                | ReconnectView::Offline { .. },
            ) => return None,
            Some(ReconnectView::GaveUp { .. }) | None => {}
        }
        let state = match &self.link {
            Link::Down if self.helper.health() == HelperHealth::Missing => {
                return Some((FailureKind::HelperMissing, None));
            }
            Link::Starting | Link::Down => return None,
            Link::Up(s) => s,
        };
        if matches!(
            state,
            TunnelState::Idle {}
                | TunnelState::Exited { .. }
                | TunnelState::Suspended { .. }
                | TunnelState::Disconnecting {}
        ) && self.kill_switch != KillSwitchStatus::Inactive
        {
            return None;
        }
        let gave_up = match self.reconnect {
            Some(ReconnectView::GaveUp { reason, .. }) => Some(failure_of_give_up(reason)),
            _ => None,
        };
        match state {
            TunnelState::Suspended { profile_id, .. } => gave_up.map(|k| (k, Some(*profile_id))),
            TunnelState::Idle {} | TunnelState::Exited { .. } => {
                if self.notice.is_some() || (self.reconnect.is_none() && self.trusted.is_some()) {
                    return None;
                }
                let p = match state {
                    TunnelState::Exited { profile_id, .. } => Some(*profile_id),
                    _ => self.last_active,
                };
                let kind = gave_up.or_else(|| self.last_error.as_ref().map(failure_of_exit))?;
                Some((kind, p))
            }
            TunnelState::Connecting { .. }
            | TunnelState::AwaitingOtp { .. }
            | TunnelState::Connected { .. }
            | TunnelState::Disconnecting {} => None,
        }
    }

    /// The card's switch over the finished `items` (first matching row of the module's table;
    /// task 045.02: its verb).
    fn card_switch(&self, items: &[ItemSpec]) -> Switch {
        let enabled_of = |id: MenuId| {
            items.iter().find_map(|i| match i {
                ItemSpec::Item {
                    id: item_id,
                    enabled,
                    checked,
                    ..
                } if *item_id == id => Some((*enabled, *checked)),
                _ => None,
            })
        };
        let checked = items.iter().find_map(|i| match i {
            ItemSpec::Item {
                id: id @ MenuId::Profile(_),
                enabled,
                checked: true,
                ..
            } => Some((*id, *enabled)),
            _ => None,
        });
        let reconnecting = self
            .reconnecting()
            .map(|(r, _)| MenuId::Profile(r))
            .and_then(|id| enabled_of(id).map(|(e, _)| (id, e)));
        let on = |(target, enabled): (MenuId, bool)| Switch {
            on: true,
            enabled,
            target: Some(target),
            verb: SwitchVerb::Disconnect,
        };
        if let Some(hit) = checked {
            on(hit)
        } else if let Some((e, _)) = enabled_of(MenuId::Disconnect) {
            on((MenuId::Disconnect, e))
        } else if let Some(hit) = reconnecting {
            Switch {
                verb: SwitchVerb::Cancel,
                ..on(hit)
            }
        } else if let Some((e, _)) = enabled_of(MenuId::CancelSignIn) {
            on((MenuId::CancelSignIn, e))
        } else if let Some((id, (e, _))) = self
            .resolved_default()
            .map(MenuId::Profile)
            .and_then(|id| enabled_of(id).map(|x| (id, x)))
        {
            Switch {
                on: false,
                enabled: e,
                target: Some(id),
                verb: SwitchVerb::Connect,
            }
        } else {
            Switch {
                on: false,
                enabled: false,
                target: None,
                verb: SwitchVerb::Connect,
            }
        }
    }

    /// The card's reconnect line and its AccessKit label (task 045.02): while `Waiting` before
    /// its deadline `Reconnecting… attempt <n> · next try in <s> s` (`<s>` rounded up), while
    /// `Waiting` past it or `Attempting` `Reconnecting… attempt <n> · trying now`; the label is
    /// `Reconnecting… attempt <n>`. `None` for every other reconnect view.
    fn reconnect_line(&self, now: Instant) -> Option<(String, String)> {
        let (n, when) = match self.reconnect {
            Some(ReconnectView::Waiting { attempt, until, .. }) if until > now => {
                let secs = (until - now).as_nanos().div_ceil(COUNTDOWN_STEP.as_nanos());
                (attempt, format!("next try in {secs} s"))
            }
            Some(
                ReconnectView::Waiting { attempt, .. } | ReconnectView::Attempting { attempt, .. },
            ) => (attempt, "trying now".to_owned()),
            _ => return None,
        };
        Some((
            format!("{} {n} · {when}", text::RECONNECTING_ATTEMPT),
            format!("{} {n}", text::RECONNECTING_ATTEMPT),
        ))
    }

    /// The Failed card's action (task 045.02, the closed table of the module docs) over the
    /// finished `items`.
    fn card_action(&self, items: &[ItemSpec]) -> Option<CardAction> {
        let (kind, p) = self.failure()?;
        let item_of = |id: MenuId| {
            items.iter().find_map(|i| match i {
                ItemSpec::Item {
                    id: item_id,
                    enabled,
                    label,
                    ..
                } if *item_id == id => Some((*enabled, label.as_str())),
                _ => None,
            })
        };
        let make = |label: Option<&str>, target: MenuId, closes: bool| {
            item_of(target).map(|(enabled, item_label)| CardAction {
                kind,
                label: label.unwrap_or(item_label).to_owned(),
                target: Some(target),
                enabled,
                closes,
            })
        };
        let listed = p.filter(|p| self.name(*p).is_some());
        let found = match (kind, listed) {
            (FailureKind::HelperMissing, _) => make(None, MenuId::HelperAction, true),
            (FailureKind::AuthRejected, Some(p)) => Some(CardAction {
                kind,
                label: text::EDIT_PROFILE.to_owned(),
                target: Some(MenuId::EditProfile(p)),
                enabled: self.quitting.is_none(),
                closes: true,
            }),
            (FailureKind::FingerprintChanged, Some(p)) => {
                make(Some(text::REVIEW_FINGERPRINT), MenuId::Profile(p), false)
            }
            (FailureKind::Other, Some(p)) => make(Some(text::TRY_AGAIN), MenuId::Profile(p), false),
            (
                FailureKind::AuthRejected | FailureKind::FingerprintChanged | FailureKind::Other,
                None,
            ) => None,
        };
        Some(found.unwrap_or_else(|| CardAction {
            kind,
            label: text::TRY_AGAIN.to_owned(),
            target: None,
            enabled: false,
            closes: false,
        }))
    }

    /// Whether the trust flow (task 013) is open: while `true`, the Profile items and
    /// `Disconnect` are disabled (`Settings…`, `View logs` and `Quit` stay enabled).
    pub const fn set_trust_busy(&mut self, busy: bool) {
        self.trust_busy = busy;
    }

    /// Shows `notice` in the status line (task 013: the trust flow's notices, which follow no
    /// click).
    pub const fn set_notice(&mut self, notice: Notice) {
        self.notice = Some(notice);
    }

    /// The click in flight.
    #[must_use]
    pub fn pending(&self) -> Option<Pending> {
        self.pending.map(|f| f.what)
    }

    /// A fresh click id.
    const fn click_id(&mut self) -> ClickId {
        self.next_click = self.next_click.wrapping_add(1);
        ClickId(self.next_click)
    }

    /// Records `what` as the click in flight and returns its id.
    const fn start_click(&mut self, what: Pending) -> ClickId {
        let click = self.click_id();
        self.pending = Some(InFlight {
            what,
            click,
            fresh: false,
        });
        click
    }

    /// The pending click's row of the module table for a Tunnel state.
    fn pending_on_state(&mut self, state: &TunnelState) {
        let Some(f) = &mut self.pending else {
            return;
        };
        if !is_fresh(f.what, state) {
            return;
        }
        match f.what {
            Pending::Connect(_) | Pending::Disconnect(_) => f.fresh = true,
            Pending::Started(_) | Pending::Stopping(_) => self.pending = None,
        }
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
            Some(
                TunnelState::Connecting { .. }
                    | TunnelState::AwaitingOtp { .. }
                    | TunnelState::Connected { .. }
            )
        )
    }

    /// `true` while a Tunnel is connecting, connected or disconnecting.
    fn busy(&self) -> bool {
        self.tunnel_up() || matches!(self.state(), Some(TunnelState::Disconnecting {}))
    }

    /// The active Profile: the id the view marks active (checked, `Disconnect <name>`) while a
    /// Tunnel is connecting, connected or disconnecting; `None` otherwise (task 011).
    #[must_use]
    pub fn active_profile(&self) -> Option<ProfileId> {
        self.active().filter(|_| self.busy())
    }

    /// The active Profile id, by the state's id only.
    fn active(&self) -> Option<ProfileId> {
        match self.state()? {
            TunnelState::Connecting { profile_id }
            | TunnelState::AwaitingOtp { profile_id }
            | TunnelState::Connected { profile_id, .. } => Some(*profile_id),
            TunnelState::Disconnecting {} => self.last_active,
            TunnelState::Idle {} | TunnelState::Exited { .. } | TunnelState::Suspended { .. } => {
                None
            }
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
        // The last-connected record (task 045.01): written when the state leaves `Connected`.
        if let Some(TunnelState::Connected {
            profile_id: was, ..
        }) = self.state()
        {
            let still =
                matches!(&state, TunnelState::Connected { profile_id, .. } if profile_id == was);
            if !still {
                self.last_connected = Some((*was, now));
            }
        }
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
            TunnelState::AwaitingOtp { profile_id } => {
                self.last_active = Some(*profile_id);
                self.last_error = None;
                self.otp_seen = Some(*profile_id);
            }
            TunnelState::Disconnecting {} | TunnelState::Suspended { .. } => self.last_error = None,
            TunnelState::Exited {
                profile_id,
                reason,
                at,
                ..
            } => {
                // Task 045.02: the exit a Cancel click dismissed, re-sent, keeps it dismissed.
                if self.dismissed != Some((*profile_id, *at)) {
                    self.last_error = Some(reason.clone());
                }
            }
            TunnelState::Idle {} => {}
        }
        if !matches!(&state, TunnelState::Exited { profile_id, at, .. }
            if self.dismissed == Some((*profile_id, *at)))
        {
            self.dismissed = None;
        }
        if matches!(state, TunnelState::Connected { .. }) {
            self.otp_seen = None;
        } else {
            self.anchor = None;
        }
        if !matches!(state, TunnelState::Connecting { .. }) {
            self.anim_start = None;
        }
        self.notice = None;
        if let Some((p, _)) = self.note
            && !matches!(&state, TunnelState::Connected { profile_id, .. } if *profile_id == p)
        {
            self.note = None;
        }
        self.pending_on_state(&state);
        let asks = self.attempt_on_state(&state);
        let ended = matches!(
            state,
            TunnelState::Idle {} | TunnelState::Exited { .. } | TunnelState::Suspended { .. }
        );
        self.link = Link::Up(state);
        if self.quitting.is_some() && ended {
            return vec![Effect::Exit(0)];
        }
        asks
    }

    /// The Helper could not be reached (or the stream failed). A pending `Connect` or
    /// `Disconnect` stays; a `Started` or `Stopping` one ends (it is applied after the click's
    /// own result, so the next subscription's states are newer than the Helper's answer).
    pub fn on_helper_down(&mut self) {
        self.link = Link::Down;
        self.kill_switch = KillSwitchStatus::Inactive;
        if matches!(
            self.pending,
            Some(f) if matches!(f.what, Pending::Started(_) | Pending::Stopping(_))
        ) {
            self.pending = None;
        }
        self.anchor = None;
        self.anim_start = None;
    }

    /// The kill switch as the Helper reports it (task 032): `Status` at start, then each
    /// `KillSwitchChanged` of the stream. Reset to `Inactive` by [`UiModel::on_helper_down`].
    pub const fn on_kill_switch(&mut self, status: KillSwitchStatus) {
        self.kill_switch = status;
    }

    /// The kill switch as last reported (task 032).
    #[must_use]
    pub const fn kill_switch(&self) -> KillSwitchStatus {
        self.kill_switch
    }

    /// `Turn Off Kill Switch` is shown (task 032): the link is `Up` with a state other than
    /// `Connected` and the kill switch is `Active` or `Degraded`.
    fn kill_switch_item(&self) -> bool {
        self.kill_switch != KillSwitchStatus::Inactive
            && matches!(&self.link, Link::Up(s) if !matches!(s, TunnelState::Connected { .. }))
    }

    /// The Helper part of the user-Connect rule (task 029): `false` while the Helper is missing
    /// or outdated or an install, update or removal runs. The Profile items that would connect
    /// and [`UiModel::begin_prompt_connect`] both check it.
    #[must_use]
    pub const fn connect_allowed(&self) -> bool {
        !self.helper.blocks_connect()
    }

    /// The Helper install model (task 029).
    #[must_use]
    pub const fn helper(&self) -> &HelperSetup {
        &self.helper
    }

    /// A Helper check answered (task 029).
    pub const fn on_helper_check(&mut self, health: HelperHealth) {
        self.helper.on_check(health);
    }

    /// A request for a Helper op from the tray or Settings (task 029): `[HelperOp(op)]` when the
    /// install model's request table allows it and no Quit waits; nothing otherwise.
    pub fn on_helper_request(&mut self, op: HelperOp) -> Vec<Effect> {
        if self.quitting.is_some() {
            return Vec::new();
        }
        self.helper.request(op).into_iter().map(effect_of).collect()
    }

    /// The uninstall confirmation's `Uninstall` (task 029.01, D3): nothing while a Quit waits
    /// or the install model refuses `Uninstall` (an op runs); else `CancelReconnect` of a
    /// Profile the Reconnect policy waits for or attempts, the menu's `Disconnect` of the active
    /// Tunnel when one is connecting, waiting for a code or connected, then `HelperOp(Uninstall)`.
    pub fn on_uninstall_confirm(&mut self) -> Vec<Effect> {
        if self.quitting.is_some() || !self.helper.allows(HelperOp::Uninstall) {
            return Vec::new();
        }
        let mut effects = Vec::new();
        if let Some((p, _)) = self.reconnecting() {
            effects.push(Effect::CancelReconnect(p));
        }
        if let Some(a) = self.active().filter(|_| self.tunnel_up()) {
            let click = self.start_click(Pending::Disconnect(a));
            self.attempt = None;
            self.note = None;
            effects.push(Effect::Disconnect(a, click));
        }
        effects.extend(self.on_helper_request(HelperOp::Uninstall));
        effects
    }

    /// A Helper op ended (task 029).
    pub fn on_helper_done(&mut self, op: HelperOp, outcome: InstallOutcome) -> Vec<Effect> {
        self.helper
            .on_done(op, outcome)
            .into_iter()
            .map(effect_of)
            .collect()
    }

    /// The Settings window's Helper row (task 029).
    #[must_use]
    pub fn helper_row(&self) -> HelperRowView {
        self.helper.row()
    }

    /// A menu click, checked against the current view.
    pub fn on_click(&mut self, id: MenuId, now: Instant) -> Vec<Effect> {
        if self.quitting.is_some() {
            return Vec::new();
        }
        let view = self.view(now);
        // Task 045.02: `EditProfile` is the card's action, not a menu item.
        let enabled = match id {
            MenuId::EditProfile(_) => view
                .card
                .action
                .as_ref()
                .is_some_and(|a| a.target == Some(id) && a.enabled),
            _ => view.item(id).is_some_and(|(e, _, _)| e),
        };
        if !enabled {
            return Vec::new();
        }
        match id {
            MenuId::Profile(p) if self.reconnecting().is_some_and(|(r, _)| r == p) => {
                self.cancel_click(p)
            }
            MenuId::EditProfile(p) => vec![Effect::EditProfile(p)],
            MenuId::Profile(p) if self.active() == Some(p) => {
                let click = self.start_click(Pending::Disconnect(p));
                self.attempt = None;
                self.note = None;
                vec![Effect::Disconnect(p, click)]
            }
            MenuId::Profile(p) => {
                let click = self.start_click(Pending::Connect(p));
                self.last_error = None;
                self.notice = None;
                self.note = None;
                self.otp_seen = None;
                self.attempt = Some(UserAttempt {
                    profile: p,
                    connecting_seen: false,
                });
                vec![Effect::Connect(p, click)]
            }
            MenuId::Disconnect => match self.active() {
                Some(a) => {
                    let click = self.start_click(Pending::Disconnect(a));
                    self.attempt = None;
                    self.note = None;
                    vec![Effect::Disconnect(a, click)]
                }
                None => Vec::new(),
            },
            MenuId::KillSwitchOff => {
                let mut fx = vec![Effect::KillSwitchOff];
                fx.extend(self.reconnecting().map(|(p, _)| Effect::CancelReconnect(p)));
                fx
            }
            MenuId::CancelSignIn => self
                .signing_in
                .map(|(_, click)| Effect::CancelSignIn(click))
                .into_iter()
                .collect(),
            MenuId::ViewLogs => vec![Effect::OpenLogs],
            MenuId::Quit if self.tunnel_up() => vec![Effect::AskQuit],
            MenuId::Quit => vec![Effect::Exit(0)],
            MenuId::Settings => vec![Effect::OpenSettings],
            MenuId::HelperAction => self
                .helper
                .tray_op()
                .map_or_else(Vec::new, |op| self.on_helper_request(op)),
            MenuId::HelperNote
            | MenuId::Status
            | MenuId::Traffic
            | MenuId::Note
            | MenuId::HotkeyNote
            | MenuId::NoProfiles => Vec::new(),
        }
    }

    /// The answer to the Quit question.
    pub fn on_quit_answer(&mut self, choice: QuitChoice, now: Instant) -> Vec<Effect> {
        match choice {
            QuitChoice::DisconnectAndQuit if !self.busy() => vec![Effect::Exit(0)],
            QuitChoice::DisconnectAndQuit => {
                self.quitting = Some(now + QUIT_WAIT);
                match self.active() {
                    // Not a click in flight: its `DisconnectDone` matches no pending click.
                    Some(a) if self.tunnel_up() => vec![Effect::Disconnect(a, self.click_id())],
                    // Already disconnecting: wait for it.
                    _ => Vec::new(),
                }
            }
            QuitChoice::KeepRunning => vec![Effect::Exit(0)],
            QuitChoice::Cancel => Vec::new(),
        }
    }

    /// How the user Connect of click `click` ended (module table). An outcome whose id is not
    /// the pending `Connect`'s is ignored. `NoPassword` asks for the password (source 1 of the
    /// module docs).
    pub fn on_connect_outcome(&mut self, click: ClickId, outcome: ConnectOutcome) -> Vec<Effect> {
        let Some(f) = self.pending else {
            return Vec::new();
        };
        if f.click != click {
            return Vec::new();
        }
        let Pending::Connect(p) = f.what else {
            return Vec::new();
        };
        if outcome != ConnectOutcome::Sent {
            self.attempt = None;
        }
        if self.signing_in.is_some_and(|(_, c)| c == click) {
            self.signing_in = None;
        }
        let mut effects = Vec::new();
        self.pending = match outcome {
            ConnectOutcome::Sent if !f.fresh => Some(InFlight {
                what: Pending::Started(p),
                ..f
            }),
            ConnectOutcome::Sent
            | ConnectOutcome::AlreadyConnected
            | ConnectOutcome::Failed
            | ConnectOutcome::AwaitingTrust
            | ConnectOutcome::SignInCancelled => None,
            ConnectOutcome::Notice(n) => {
                self.notice = Some(n);
                None
            }
            ConnectOutcome::NoPassword => {
                effects.push(Effect::AskPassword(p, Cause::NoPassword));
                None
            }
        };
        effects
    }

    /// The Disconnect command of click `click` returned (whatever its reply), per the module
    /// table. A `DisconnectDone` whose id is not the pending `Disconnect`'s is ignored.
    pub fn on_disconnect_done(&mut self, click: ClickId) {
        let Some(f) = self.pending else {
            return;
        };
        if f.click != click {
            return;
        }
        let Pending::Disconnect(a) = f.what else {
            return;
        };
        self.pending = if f.fresh {
            None
        } else {
            Some(InFlight {
                what: Pending::Stopping(a),
                ..f
            })
        };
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
    /// (while `Starting`), the reconnect countdown step, the hotkey note's end (task 024) and,
    /// while `Idle` or `Exited` with a last-connected record, its next minute (under one hour
    /// since the record) or hour (task 045.01).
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
        let countdown = match self.reconnect {
            Some(ReconnectView::Waiting { until, .. }) if until > now => {
                let left = until - now;
                let whole = left.as_nanos().div_ceil(COUNTDOWN_STEP.as_nanos()) - 1;
                let k = u32::try_from(whole).unwrap_or(u32::MAX);
                Some(until.checked_sub(COUNTDOWN_STEP * k).unwrap_or(until))
            }
            _ => None,
        };
        let note = self.hotkey_note.filter(|t| *t > now);
        // The last-connected subtitle's step (task 045.01): each minute under one hour, then
        // each hour.
        let ago = match (self.state(), self.last_connected) {
            (Some(TunnelState::Idle {} | TunnelState::Exited { .. }), Some((_, at))) => {
                let unit = if now.saturating_duration_since(at) < Duration::from_secs(3600) {
                    Duration::from_secs(60)
                } else {
                    Duration::from_secs(3600)
                };
                Some(step(at, unit))
            }
            _ => None,
        };
        [uptime, anim, self.quitting, tray, countdown, note, ago]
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

    #[allow(
        clippy::too_many_lines,
        reason = "one flat match: the status table of the module docs"
    )]
    fn icon_and_status(&self, now: Instant) -> (IconKind, String) {
        if self.link == Link::Starting {
            return (IconKind::Disconnected, "Starting…".to_owned());
        }
        let name_of = |id: ProfileId| self.name(id).unwrap_or("unknown Profile");
        if let Some((p, _)) = self.signing_in {
            return (
                IconKind::Connecting,
                self.name(p).map_or_else(
                    || "Signing in (unknown Profile) in your browser…".to_owned(),
                    |n| format!("Signing in to {n} in your browser…"),
                ),
            );
        }
        if let Link::Up(TunnelState::AwaitingOtp { profile_id }) = &self.link {
            return (
                IconKind::Connecting,
                format!("Waiting for code — {}", name_of(*profile_id)),
            );
        }
        match self.reconnect {
            Some(ReconnectView::Waiting {
                profile_id,
                attempt,
                until,
            }) => {
                let left = until.saturating_duration_since(now);
                let secs = left.as_nanos().div_ceil(COUNTDOWN_STEP.as_nanos());
                return (
                    IconKind::Reconnecting,
                    format!(
                        "Reconnecting to {} (attempt {attempt}) in {secs} s…",
                        name_of(profile_id)
                    ),
                );
            }
            Some(ReconnectView::Attempting {
                profile_id,
                attempt,
            }) => {
                return (
                    IconKind::Reconnecting,
                    format!(
                        "Reconnecting to {} (attempt {attempt})…",
                        name_of(profile_id)
                    ),
                );
            }
            Some(ReconnectView::Suspended { profile_id }) => {
                return (
                    IconKind::Disconnected,
                    format!("Paused for sleep — {}", name_of(profile_id)),
                );
            }
            Some(ReconnectView::Offline { profile_id, .. }) => {
                return (
                    IconKind::Reconnecting,
                    format!("Waiting for network — {}", name_of(profile_id)),
                );
            }
            Some(ReconnectView::GaveUp { .. }) | None => {}
        }
        let state = match &self.link {
            Link::Starting => return (IconKind::Disconnected, "Starting…".to_owned()),
            Link::Down if self.helper.health() == HelperHealth::Missing => {
                return (IconKind::Error, text::INSTALL_HELPER_TEXT.to_owned());
            }
            Link::Down => return (IconKind::Error, HELPER_DOWN_TEXT.to_owned()),
            Link::Up(s) => s,
        };
        if matches!(
            state,
            TunnelState::Idle {}
                | TunnelState::Exited { .. }
                | TunnelState::Suspended { .. }
                | TunnelState::Disconnecting {}
        ) {
            match self.kill_switch {
                KillSwitchStatus::Active => {
                    return (IconKind::Error, text::KILL_SWITCH_ON.to_owned());
                }
                KillSwitchStatus::Degraded => {
                    return (IconKind::Error, text::KILL_SWITCH_DEGRADED.to_owned());
                }
                KillSwitchStatus::Inactive => {}
            }
        }
        match state {
            TunnelState::Connecting { profile_id } => (
                IconKind::Connecting,
                self.name(*profile_id).map_or_else(
                    || "Connecting (unknown Profile)…".to_owned(),
                    |n| format!("Connecting to {n}…"),
                ),
            ),
            TunnelState::Connected { .. } => {
                let status = self.connected_fields(now).map_or_else(
                    || "Connected (unknown Profile)".to_owned(),
                    |fields| join_fields(&fields),
                );
                (IconKind::Connected, status)
            }
            TunnelState::AwaitingOtp { profile_id } => (
                IconKind::Connecting,
                format!("Waiting for code — {}", name_of(*profile_id)),
            ),
            TunnelState::Disconnecting {} => (IconKind::Disconnected, "Disconnecting…".to_owned()),
            TunnelState::Suspended { profile_id, .. } => match self.reconnect {
                Some(ReconnectView::GaveUp { reason, attempts }) => gave_up_row(reason, attempts),
                None if self.trusted.is_some() => self.trusted_row(),
                _ => (
                    IconKind::Disconnected,
                    format!("Paused for sleep — {}", name_of(*profile_id)),
                ),
            },
            TunnelState::Idle {} | TunnelState::Exited { .. } => {
                if let Some(n) = self.notice {
                    let icon = if n.is_error() {
                        IconKind::Error
                    } else {
                        IconKind::Disconnected
                    };
                    (icon, n.text().to_owned())
                } else if self.reconnect.is_none() && self.trusted.is_some() {
                    self.trusted_row()
                } else if let Some(ReconnectView::GaveUp { reason, attempts }) = self.reconnect {
                    gave_up_row(reason, attempts)
                } else if let Some(reason) = &self.last_error {
                    (IconKind::Error, format!("Error: {}", reason_text(reason)))
                } else {
                    (IconKind::Disconnected, "Disconnected".to_owned())
                }
            }
        }
    }

    /// The three parts of the `Connected` status line (`<name> · <ip> · up 1h 23m`) while the
    /// link is `Up(Connected)` of a listed Profile; `None` otherwise (task 043: the card's
    /// fields, built by the same code as the status line).
    fn connected_fields(&self, now: Instant) -> Option<Vec<(CardField, String)>> {
        let Link::Up(TunnelState::Connected { profile_id, ip, .. }) = &self.link else {
            return None;
        };
        let name = self.name(*profile_id)?;
        let up = self.anchor.map_or(Duration::ZERO, |(_, _, at)| {
            now.saturating_duration_since(at)
        });
        Some(vec![
            (CardField::Profile, name.to_owned()),
            (CardField::Ip, ip.to_string()),
            (CardField::Uptime, uptime_text(up)),
        ])
    }

    /// The popover's status card over the finished `items` (task 043): the title of `icon`,
    /// the connected fields, the switch (first matching row of the module's table) and the
    /// marked Profile.
    fn card(&self, icon: IconKind, status: &str, now: Instant, items: &[ItemSpec]) -> Card {
        let fields = if icon == IconKind::Connected {
            self.connected_fields(now).unwrap_or_default()
        } else {
            Vec::new()
        };
        let title = card_title(icon);
        // `subtitle` is finished below, once the switch is known (the no-Default hint).
        let subtitle = if !fields.is_empty() {
            None
        } else if status != title {
            Some(status.to_owned())
        } else {
            self.last_connected.and_then(|(id, at)| {
                self.name(id).map(|name| {
                    format!(
                        "{} {} · {name}",
                        text::LAST_CONNECTED,
                        text::ago_text(now.saturating_duration_since(at))
                    )
                })
            })
        };
        let switch = self.card_switch(items);
        // Task 045.04: Disconnected, no other status line, Profiles listed and no target for
        // the switch (no Default Profile): the hint replaces the last-connected line.
        let subtitle = if icon == IconKind::Disconnected
            && status == title
            && switch.target.is_none()
            && !self.profiles.is_empty()
        {
            Some(text::NO_DEFAULT_HINT.to_owned())
        } else {
            subtitle
        };
        let marked = match (self.active(), self.state()) {
            (Some(a), Some(TunnelState::Connected { .. })) if self.busy() => Some((a, Dot::Up)),
            (Some(a), Some(_)) if self.busy() => Some((a, Dot::Busy)),
            _ => self.reconnecting().map(|(r, _)| (r, Dot::Busy)),
        };
        let (subtitle, subtitle_label) = match self.reconnect_line(now) {
            Some((line, label)) => (Some(line), Some(label)),
            None => (subtitle, None),
        };
        let traffic = match self.traffic {
            Some(CounterLine::Totals(t)) if !fields.is_empty() => Some(t),
            _ => None,
        };
        Card {
            title,
            fields,
            switch,
            marked,
            subtitle,
            traffic,
            subtitle_label,
            action: self.card_action(items),
        }
    }

    /// The trusted-network row of the status table (task 023).
    fn trusted_row(&self) -> (IconKind, String) {
        let text = self
            .trusted
            .as_ref()
            .map_or_else(|| "Disconnected".to_owned(), crate::trust::status_text);
        (IconKind::Disconnected, text)
    }

    /// The menu's head before the first separator: the status line, then `helper_action` and
    /// `helper_note` (task 029), `Traffic`, the note, `Cancel sign-in` and `Turn Off Kill
    /// Switch`, each only while its condition holds.
    fn head_items(&self, status: &str, now: Instant) -> Vec<ItemSpec> {
        let mut items = vec![ItemSpec::item(
            MenuId::Status,
            status.to_owned(),
            false,
            false,
        )];
        if let Some((label, enabled)) = self.helper.tray_action() {
            items.push(ItemSpec::item(
                MenuId::HelperAction,
                label,
                enabled && self.quitting.is_none(),
                false,
            ));
        }
        if let Some(note) = self.helper.failure_text() {
            items.push(ItemSpec::item(MenuId::HelperNote, note, false, false));
        }
        if let (Link::Up(TunnelState::Connected { .. }), Some(line)) = (&self.link, self.traffic) {
            items.push(ItemSpec::item(MenuId::Traffic, line.text(), false, false));
        }
        if let Some((_, e)) = self.note {
            items.push(ItemSpec::item(
                MenuId::Note,
                save_note_text(e),
                false,
                false,
            ));
        }
        if self.hotkey_note.is_some_and(|until| now < until) {
            items.push(ItemSpec::item(
                MenuId::HotkeyNote,
                NO_DEFAULT_PROFILE,
                false,
                false,
            ));
        }
        if self.signing_in.is_some() {
            items.push(ItemSpec::item(
                MenuId::CancelSignIn,
                "Cancel sign-in",
                self.quitting.is_none(),
                false,
            ));
        }
        if self.kill_switch_item() {
            items.push(ItemSpec::item(
                MenuId::KillSwitchOff,
                text::TURN_OFF_KILL_SWITCH,
                self.quitting.is_none(),
                false,
            ));
        }
        items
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
        let mut items = self.head_items(&status, now);
        items.push(ItemSpec::Separator);
        let active = self.active();
        let frozen = self.frozen_by().is_some();
        if self.profiles.is_empty() {
            let label = if self.unreadable {
                PROFILES_UNREADABLE
            } else {
                NO_PROFILES
            };
            items.push(ItemSpec::item(MenuId::NoProfiles, label, false, false));
        }
        let empty = self.profiles.is_empty().then_some(if self.unreadable {
            EmptyKind::Unreadable
        } else {
            EmptyKind::NoProfiles
        });
        let reconnecting = self.reconnecting();
        let cancel_frozen = self.pending.is_some() || self.quitting.is_some();
        let mut profiles = Vec::new();
        for p in &self.profiles {
            let default = self.default == Some(p.id);
            let plain = p.name.as_str();
            let shown = if default {
                format!("{} {plain}", text::DEFAULT_MARK)
            } else {
                plain.to_owned()
            };
            let info = |row: String, trailing: Option<&'static str>| ProfileInfo {
                id: p.id,
                shown: row,
                trailing,
                default,
                line: p.address.as_ref().map(text::profile_line),
            };
            if reconnecting.is_some_and(|(r, _)| r == p.id) {
                items.push(ItemSpec::item(
                    MenuId::Profile(p.id),
                    format!("Cancel reconnect {shown}"),
                    !cancel_frozen,
                    false,
                ));
                profiles.push(info(format!("Cancel reconnect {plain}"), None));
                continue;
            }
            let is_active = active == Some(p.id) && self.busy();
            let (label, trailing) = if is_active {
                (format!("Disconnect {shown}"), Some(text::ROW_DISCONNECT))
            } else {
                (shown, None)
            };
            profiles.push(info(plain.to_owned(), trailing));
            let attempting = reconnecting.is_some_and(|(_, a)| a);
            let enabled = !frozen
                && !attempting
                && (if self.busy() { is_active } else { true })
                && (is_active || self.connect_allowed());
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
            ItemSpec::item(MenuId::Settings, "Settings…", true, false),
            ItemSpec::item(MenuId::ViewLogs, "View logs", true, false),
            ItemSpec::item(MenuId::Quit, "Quit", true, false),
        ]);
        let hint = self
            .resolved_default()
            .zip(self.hotkey)
            .map(|(d, s)| (MenuId::Profile(d), s));
        let card = self.card(icon, &status, now, &items);
        View {
            icon,
            frame,
            status,
            items,
            hint,
            card,
            empty,
            profiles,
        }
    }
}

/// The menu effect of an install-model effect.
const fn effect_of(e: SetupEffect) -> Effect {
    match e {
        SetupEffect::Run(op) => Effect::HelperOp(op),
        SetupEffect::Check => Effect::CheckHelper,
        SetupEffect::Nudge => Effect::NudgeLink,
        SetupEffect::FinishUninstall => Effect::FinishUninstall,
    }
}

/// The card's fields joined as the `Connected` status line.
fn join_fields(fields: &[(CardField, String)]) -> String {
    fields
        .iter()
        .map(|(_, v)| v.as_str())
        .collect::<Vec<_>>()
        .join(" · ")
}

/// The give-up row of the status table: the `Error` icon and
/// `Error: <text> — gave up after <n> attempts` (`1 attempt`).
fn gave_up_row(reason: GiveUpReason, attempts: u32) -> (IconKind, String) {
    let unit = if attempts == 1 { "attempt" } else { "attempts" };
    (
        IconKind::Error,
        format!("Error: {} — gave up after {attempts} {unit}", reason.text()),
    )
}

/// The failure kind of an exit reason (task 045.02; exhaustive, no default arm).
const fn failure_of_exit(reason: &ExitReason) -> FailureKind {
    match reason {
        ExitReason::AuthFailed => FailureKind::AuthRejected,
        ExitReason::CertMismatch { .. } | ExitReason::CertUntrusted { .. } => {
            FailureKind::FingerprintChanged
        }
        ExitReason::CookieRejected
        | ExitReason::UnexpectedPrompt
        | ExitReason::OtpTimeout
        | ExitReason::Exited { .. } => FailureKind::Other,
    }
}

/// The failure kind of a give-up reason (task 045.02; exhaustive, no default arm).
const fn failure_of_give_up(reason: GiveUpReason) -> FailureKind {
    match reason {
        GiveUpReason::AuthFailed => FailureKind::AuthRejected,
        GiveUpReason::CertUntrusted | GiveUpReason::CertMismatch => FailureKind::FingerprintChanged,
        GiveUpReason::TooManyFailures
        | GiveUpReason::BudgetExceeded
        | GiveUpReason::NoPassword
        | GiveUpReason::KeychainLocked
        | GiveUpReason::KeychainDenied
        | GiveUpReason::NoFingerprint
        | GiveUpReason::OtpNeeded
        | GiveUpReason::SignInNeeded => FailureKind::Other,
    }
}
