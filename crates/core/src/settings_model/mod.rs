//! The Settings window's view model (task 011): one state value, [`SettingsState`], updated by
//! messages ([`SettingsMsg`]), and a pure function from it to what the window draws
//! ([`SettingsView`]). No OS call, no egui, no thread: the store and Keychain work it asks for is
//! a [`Job`] the caller runs on a worker, whose [`JobResult`] comes back as a message.
//!
//! One job runs at a time (`busy`). Message filters (closed allow-lists; an exhaustive `match`
//! on [`SettingsMsg`], so a new variant fails to compile until it is placed):
//!
//! | state | messages that pass | every other message |
//! | --- | --- | --- |
//! | busy | `Worker`, `Active`, `CloseRequested`, `Answer(Cancel)`, `Answer(Discard)`, `SetOpenAtLogin(_)`, `OpenLoginItems`, `LoginItemDone(_)`, `Shown`, `SetConnectOnLaunch(_)`, `SetShowInDock(_)`, `App(_)`, `Tab(_)`, `Search(_)`, `History(_)`, `Trusted(_)`, `Location(_)`, `CurrentSsid(_)`, `Hotkey(_)` | ignored |
//! | read-only | `Select`, `CloseRequested`, `Answer(Cancel)`, `Answer(Discard)`, `Worker`, `Active`, `SetOpenAtLogin(_)`, `OpenLoginItems`, `LoginItemDone(_)`, `Shown`, `Import(Cancel)`, `SetConnectOnLaunch(_)`, `SetShowInDock(_)`, `App(_)`, `Tab(_)`, `Search(_)`, `History(_)`, `Trusted(_)`, `Location(_)`, `CurrentSsid(_)`, `Hotkey(_)` | ignored |
//! | a prompt is open | `Answer(_)`, `Worker`, `Active`, `LoginItemDone(_)`, `Shown`, `App(_)`, `History(Done(_))`, `Location(_)`, `CurrentSsid(_)`, `Hotkey(Status(_))` | ignored |
//! | the import sheet is open | `Import(_)`, `Worker`, `Active`, `LoginItemDone(_)`, `Shown`, `App(_)`, `History(Done(_))`, `Location(_)`, `CurrentSsid(_)`, `Hotkey(Status(_))` | ignored |
//! | the History confirm is open (task 027) | `History(ConfirmClear)`, `History(CancelClear)`, `History(Done(_))`, `Worker`, `Active`, `LoginItemDone(_)`, `Shown`, `App(_)`, `Location(_)`, `CurrentSsid(_)`, `Hotkey(Status(_))` | ignored |
//!
//! When more than one state holds, a message must pass every one of them (the intersection).
//!
//! The `Toggle VPN shortcut` recorder (task 024) is a [`HotkeySection`] (module `hotkey`): a
//! message that passes the filters ends a running recording first, except the recorder's own
//! `Key`, `Tried` and `Status` messages and `Worker`, `Active`, `App`, `LoginItemDone`, `Shown`,
//! `Location`, `CurrentSsid` and `History(Done)` (`ends_recording`, an exhaustive match). The
//! recorder asks for a probe with [`SettingsEffect::TryHotkey`] and saves with
//! `AppJob::SetHotkey`.
//!
//! The text fields are the only input that is not a message: the window edits them in place,
//! and only through [`SettingsState::edit`] ([`FormEdit`]), which hands a field over as
//! editable only while the view enables it. No other method returns the buffers mutably.
//!
//! While the editor is dirty, each message that replaces its form (`Select` of another
//! Profile, `Add`, `Duplicate`, `CloseRequested`) opens the `Save` / `Discard` / `Cancel`
//! prompt first.
//!
//! The password typed lives only in [`PasswordBuffer`]; it is cleared after every Save result,
//! on Revert, on a Profile switch and with the state on close. The TOTP secret typed (task 019)
//! lives in its own [`PasswordBuffer`] under the same rule; a stored TOTP secret is never read
//! back: the window learns only whether one is stored ([`TotpStatus`]).
//!
//! The History tab (task 027) is a [`HistoryTab`] (module `history`): `Tab(_)` and `History(_)`
//! messages; its requests carry its own `WindowEpoch`.
//!
//! The General section (Open at login, task 021) is a [`LoginItemModel`]: it sends a register or
//! unregister call only for the (status, app location) pairs its module docs list, with nothing in
//! flight, keeps at most one queued intent, and applies only results that carry its own
//! `WindowEpoch` and in-flight job. `Shown` and `Tab(General)` re-read the status when nothing is
//! in flight (task 021.01).
//!
//! The Default Profile controls (task 022) are a [`DefaultSection`]: `MakeDefault` and
//! `SetConnectOnLaunch` become [`SettingsEffect::App`] jobs only while `settings.toml` is
//! writable and no app job is in flight; `App` carries the worker's [`AppSnapshot`].
//! `MakeDefault` also needs the editor to be editable with a saved Profile selected that is not
//! already the Default Profile.
//!
//! The `Show in Dock while a window is open` toggle (task 046) is a [`DockSection`]:
//! `SetShowInDock` becomes an [`SettingsEffect::App`] job only while `settings.toml` is writable,
//! no job of its own is in flight and the value differs; it passes the filters like
//! `SetConnectOnLaunch`. After a `Saved` or `Duplicated` result whose effects don't close the
//! window, the window shows the Profiles tab, reveals the saved Profile in the list
//! ([`SettingsView::reveal`]) while it is still selected, and asks for
//! [`SettingsEffect::FocusWindow`] first.
//!
//! The Trusted networks section (task 023) is a [`TrustedSection`]: `Add`, `AddCurrent`,
//! `Remove` and `SetDisconnect` become [`SettingsEffect::App`] jobs only while `settings.toml` is
//! writable and no job of its own is in flight; `RequestLocation` is made only by `Add` to an
//! empty list and by `AddCurrent`, each while the Location authorization is `NotDetermined` or
//! not yet known; `ReadCurrentSsid` only by `AddCurrent`; `OpenPrivacySettings` only by the
//! note's button. `Trusted(_)`, `Location(_)` and `CurrentSsid(_)` pass the busy and read-only
//! filters (they touch no Profile); only `Location(_)` and `CurrentSsid(_)` pass while a prompt or
//! the import sheet is open.

pub mod dock;
pub mod form;
pub mod general;
pub mod history;
pub mod hotkey;
pub mod import;
pub mod launch;
pub mod live;
pub mod password_buffer;
pub mod text;
pub mod trusted;

#[cfg(test)]
mod default_tests;
#[cfg(test)]
mod dns_tests;
#[cfg(test)]
mod dock_tests;
#[cfg(test)]
mod history_tests;
#[cfg(test)]
mod hotkey_tests;
#[cfg(test)]
mod import_tests;
#[cfg(test)]
mod kill_switch_tests;
#[cfg(test)]
mod live_tests;
#[cfg(test)]
mod login_tests;
#[cfg(test)]
mod routing_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod totp_tests;
#[cfg(test)]
mod trusted_tests;
#[cfg(test)]
mod ui_refresh_tests;

use std::fmt;

use crate::credentials::CredentialError;
use crate::import::{ImportError, ImportReport, ImportSource};
use crate::login_item::{LoginItemRequest, LoginItemResult};
use crate::profile::{
    Auth, DnsMode, Fingerprint, LoadError, MAX_PROFILES, MAX_ROUTES, Profile, ProfileId,
    ProfileInput, Protocol, RoutingMode, ServerUrl, StoreError, Username,
};
use crate::totp::TotpSecret;

pub use dock::{DockSection, DockView};
pub use form::{
    DnsList, FormBuffers, FormEdit, FormField, KeychainPlan, PlanInput, PlanKind, RouteList,
    Secret, Text, ValidForm, keychain_plan, sso_keychain_plan, validate,
};
pub use general::{GeneralView, LoginItemModel};
pub use history::{
    HistoryJob, HistoryMsg, HistoryOutcome, HistoryRequest, HistoryResult, HistoryRow, HistoryTab,
    HistoryView, SettingsTab,
};
pub use hotkey::{HotkeyMsg, HotkeySection, HotkeyView};
pub use import::{
    ImportEdit, ImportMsg, ImportRow, ImportSheet, ImportView, NotImportedRow, SheetStatus,
};
pub use launch::{AppJob, AppJobError, AppSeq, AppSnapshot, DefaultSection, LaunchView};
pub use password_buffer::PasswordBuffer;
pub use trusted::{CurrentSsid, CurrentSsidError, TrustedMsg, TrustedSection, TrustedView};

use import::SheetOut;

use form::Fields;

/// Whether a password is stored for the selected Profile (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordStatus {
    /// An item exists.
    Stored,
    /// No item exists (also every new draft).
    NotStored,
    /// The probe failed (for example a locked Keychain).
    Unknown,
}

/// Whether a TOTP secret is stored for the selected Profile (task 019, closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TotpStatus {
    /// An item exists.
    Stored,
    /// No item exists (also every new draft).
    NotStored,
    /// The lookup failed (for example a locked Keychain).
    Unknown,
}

/// How a Save's TOTP step ended (task 019).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TotpSave {
    /// What is stored after the Save.
    pub status: TotpStatus,
    /// The `set_totp` error, when the form held a TOTP secret and storing it failed.
    pub failed: Option<CredentialError>,
}

/// Why the store is read-only (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadOnlyCause {
    /// `profiles.toml` failed to load.
    Load(LoadError),
    /// The Profile folder could not be opened at start.
    Unavailable,
}

/// Which Profile a Save writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveTarget {
    /// A new Profile (001 `add`).
    New,
    /// This Profile (001 `update`).
    Existing(ProfileId),
}

/// What a Save does with the stored Server fingerprint (task 013, closed list). The form's
/// fingerprint text is never written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FingerprintPlan {
    /// Write the pin the Profile has in the store when the job runs (`None` for a new Profile).
    Keep,
    /// Write `None`: the user pressed `Clear` on this Profile since its form was loaded.
    Clear,
}

/// Why a `Pin` job wrote nothing (closed list, task 013).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinRefusal {
    /// No Profile with that id is saved.
    Gone,
    /// The Profile's server or stored pin is no longer the one the user saw.
    Changed,
    /// 001's store refused the update.
    Store(StoreError),
}

/// Work for the store and Keychain worker (closed list). `Debug` prints no secret (the
/// password's own `Debug` is redacted; usernames and the input redact themselves).
#[derive(Debug)]
#[allow(
    clippy::large_enum_variant,
    reason = "a Job travels boxed (`SettingsEffect::Run(Box<Job>)`); `Save` grew with task 025's routing lists"
)]
pub enum Job {
    /// Re-read `profiles.toml` and list the Profiles.
    Load,
    /// Whether a password is stored for `id` and its saved `username`.
    Status {
        /// The Profile.
        id: ProfileId,
        /// Its saved username (never the editor's unsaved text).
        username: Username,
    },
    /// Save the editor, then run the Keychain plan.
    Save {
        /// Add or update.
        target: SaveTarget,
        /// The validated input.
        input: ProfileInput,
        /// The Keychain steps.
        keychain: KeychainPlan,
        /// What to write as the Server fingerprint (task 013).
        fingerprint: FingerprintPlan,
        /// The TOTP secret to store after the Profile write (task 019), when one was typed.
        totp: Option<TotpSecret>,
    },
    /// Store `pin` as Profile `id`'s Server fingerprint, only while its server is `server` and
    /// its stored pin is `expected` (task 013; the trust flow's job, not the window's).
    Pin {
        /// The Profile.
        id: ProfileId,
        /// The server the pin was presented by.
        server: ServerUrl,
        /// The pin the user saw stored (`None` on first use).
        expected: Option<Fingerprint>,
        /// The pin to store.
        pin: Fingerprint,
    },
    /// Duplicate a Profile (no credential call).
    Duplicate(ProfileId),
    /// Delete a Profile and every Keychain item of its id.
    Delete(ProfileId),
    /// Delete every Keychain item of a Profile's id (its passwords, Session cookie and TOTP
    /// secret).
    Forget(ProfileId),
    /// Delete a Profile's TOTP secret (task 019).
    RemoveTotp(ProfileId),
    /// Read an import source (task 033); no store or Keychain call.
    ReadImport {
        /// The read number (unique in the process).
        seq: u64,
        /// What to read.
        source: ImportSource,
    },
    /// Add these Profiles in one save (task 033), names clash-renamed first; no Keychain call.
    Import {
        /// The checked candidates, usernames filled.
        inputs: Vec<ProfileInput>,
    },
}

/// A Keychain step that failed (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeychainOp {
    /// Storing the password.
    Set,
    /// Deleting the password (Remember turned off).
    Remove,
    /// Reading or storing the password under the new username.
    Move,
    /// Deleting the password of the old username.
    RemoveOld,
    /// Deleting the Session cookie.
    RemoveCookie,
    /// Deleting the TOTP secret of a Profile switched to SSO (task 020).
    RemoveTotp,
}

/// How a Save's Keychain plan ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeychainOutcome {
    /// Every step ran (a `NotFound` on a delete counts as done).
    Done,
    /// This step failed with this error; the later steps follow the plan's rules.
    Failed {
        /// The step.
        op: KeychainOp,
        /// The error.
        error: CredentialError,
    },
}

/// What a job did (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// `Load` ran.
    Loaded,
    /// `Status` ran.
    Status {
        /// The Profile.
        id: ProfileId,
        /// What is stored.
        status: PasswordStatus,
        /// Whether a TOTP secret is stored (task 019).
        totp: TotpStatus,
    },
    /// The Profile was saved.
    Saved {
        /// Its id (new for an add).
        id: ProfileId,
        /// What is stored after the Keychain plan.
        status: PasswordStatus,
        /// How the Keychain plan ended.
        keychain: KeychainOutcome,
        /// How the TOTP step ended (task 019).
        totp: TotpSave,
    },
    /// The store refused the Save; no Keychain call ran.
    SaveRefused(StoreError),
    /// A `Pin` job stored the pin (task 013).
    Pinned {
        /// The Profile.
        id: ProfileId,
        /// The stored pin.
        pin: Fingerprint,
    },
    /// A `Pin` job wrote nothing (task 013).
    PinRefused {
        /// The Profile.
        id: ProfileId,
        /// Why.
        why: PinRefusal,
    },
    /// The copy's id.
    Duplicated(ProfileId),
    /// The store refused the Duplicate.
    DuplicateRefused(StoreError),
    /// The Profile was deleted.
    Deleted {
        /// Its id.
        id: ProfileId,
        /// The Keychain delete's result.
        keychain: Result<(), CredentialError>,
    },
    /// The store refused the Delete; no Keychain call ran.
    DeleteRefused(StoreError),
    /// `Forget` ran.
    Forgot {
        /// The Profile.
        id: ProfileId,
        /// The Keychain delete's result.
        result: Result<(), CredentialError>,
        /// What is stored afterwards.
        status: PasswordStatus,
        /// Whether a TOTP secret is stored afterwards (task 019).
        totp: TotpStatus,
    },
    /// `RemoveTotp` ran (task 019).
    TotpRemoved {
        /// The Profile.
        id: ProfileId,
        /// The Keychain delete's result (`NotFound` counts as done).
        result: Result<(), CredentialError>,
        /// Whether a TOTP secret is stored afterwards.
        totp: TotpStatus,
    },
    /// `ReadImport` ran.
    ImportRead {
        /// The read number.
        seq: u64,
        /// The report or the refusal.
        result: Result<ImportReport, ImportError>,
    },
    /// The Profiles were imported (their new ids).
    Imported(Vec<ProfileId>),
    /// The store refused the import; nothing was written.
    ImportRefused(StoreError),
}

/// A job's result: the store's list after it, whether the store is read-only, and the outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobResult {
    /// The Profiles in file order (empty while read-only).
    pub list: Vec<Profile>,
    /// Why the store is read-only, when it is.
    pub read_only: Option<ReadOnlyCause>,
    /// What the job did.
    pub outcome: Outcome,
}

/// A prompt button (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptChoice {
    /// `Save` (unsaved-changes prompt).
    Save,
    /// `Discard` (unsaved-changes prompt).
    Discard,
    /// `Delete` / `Forget` (confirmations).
    Confirm,
    /// `Cancel`.
    Cancel,
}

/// What follows an unsaved-changes prompt (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum After {
    /// Close the window.
    Close,
    /// Select this Profile.
    Select(ProfileId),
    /// Start a new Profile.
    Add,
    /// Duplicate the selected Profile.
    Duplicate,
}

/// An open prompt (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prompt {
    /// Unsaved changes; `can_save` is `false` when it was opened while a job ran.
    Unsaved {
        /// What follows.
        then: After,
        /// Whether `Save` is offered.
        can_save: bool,
    },
    /// Confirm deleting this Profile.
    ConfirmDelete(ProfileId),
    /// Confirm forgetting this Profile's saved password and session.
    ConfirmForget(ProfileId),
    /// Confirm removing this Profile's TOTP secret (task 019).
    ConfirmRemoveTotp(ProfileId),
}

/// A message to the state (closed list). Text edits happen in place in [`FormBuffers`], so no
/// message carries typed text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsMsg {
    /// A list row was clicked.
    Select(ProfileId),
    /// `+`.
    Add,
    /// `Duplicate`.
    Duplicate,
    /// `Delete`.
    DeleteClicked,
    /// `Forget password`.
    ForgetClicked,
    /// `Remove TOTP` (task 019; off for an SSO form, task 020).
    RemoveTotpClicked,
    /// The fingerprint's `Clear`.
    ClearFingerprint,
    /// `Remember password` changed.
    SetRemember(bool),
    /// `Change` on a stored secret's `In Keychain` row (task 042): reveals the empty field;
    /// acts only as [`SettingsView::change_password`] / [`SettingsView::change_totp`] say.
    ChangeSecret(SecretKind),
    /// `Cancel` under a revealed field (task 042): clears what was typed and shows
    /// `In Keychain` again; ignored unless `Change` was clicked.
    CancelChange(SecretKind),
    /// The protocol drop-down changed. A protocol other than `AnyConnect` also sets the
    /// Authentication choice back to `Password` (task 020).
    SetProtocol(crate::profile::Protocol),
    /// The Authentication choice changed (task 020); `Sso` is ignored while the protocol isn't
    /// `AnyConnect`.
    SetAuth(crate::profile::Auth),
    /// The Routing choice changed (task 025). The `Only these networks` rows are kept.
    SetRoutingMode(RoutingMode),
    /// `Add network` under a route list (task 025): one empty row; ignored at 64 rows.
    AddNetwork(RouteList),
    /// `Remove` on a route list's row (task 025); an index past the list is ignored. A removal
    /// clears the inline errors (the rows after it move up).
    RemoveNetwork(RouteList, usize),
    /// The DNS choice changed (task 026). The `DNS servers` and `Search domains` rows are kept.
    SetDnsMode(DnsMode),
    /// `Add server` / `Add domain` under a DNS list (task 026): one empty row; ignored in
    /// `Server` mode and at the list's cap (4 servers, 8 domains).
    AddDnsEntry(DnsList),
    /// `Remove` on a DNS list's row (task 026); an index past the list is ignored. A removal
    /// clears the inline errors (the rows after it move up).
    RemoveDnsEntry(DnsList, usize),
    /// The `Kill switch` toggle changed (task 032).
    SetKillSwitch(bool),
    /// The `Allow local network` toggle changed (task 032); kept while the kill switch is off.
    SetAllowLan(bool),
    /// `Save` (or Return in the form).
    Save,
    /// `Revert`.
    Revert,
    /// The window's close button.
    CloseRequested,
    /// A prompt button (Return = the default, Escape = `Cancel`).
    Answer(PromptChoice),
    /// A job's result.
    Worker(JobResult),
    /// The active Profile changed (the menu's Tunnel state).
    Active(Option<ProfileId>),
    /// `Import…` (task 033).
    OpenImport,
    /// A message of the import sheet.
    Import(ImportMsg),
    /// `Open at login` changed (task 021).
    SetOpenAtLogin(bool),
    /// `Open Login Items…`.
    OpenLoginItems,
    /// A login-item job's result.
    LoginItemDone(LoginItemResult),
    /// The open window was shown again (task 021.01): re-read the login item's status.
    Shown,
    /// `Make Default` for the selected Profile (task 022).
    MakeDefault,
    /// The Connect on launch toggle was set (task 022).
    SetConnectOnLaunch(bool),
    /// The Show in Dock toggle was set (task 046).
    SetShowInDock(bool),
    /// The Settings worker reported the app settings (task 022).
    App(Box<AppSnapshot>),
    /// A message of the Trusted networks section (task 023).
    Trusted(TrustedMsg),
    /// The Location authorization the Agent reported (task 023).
    Location(crate::trust::LocationAuth),
    /// The answer to `ReadCurrentSsid` (task 023).
    CurrentSsid(CurrentSsid),
    /// A tab was selected (task 027).
    Tab(SettingsTab),
    /// The Profile list's search text (task 045): kept to its first [`SEARCH_MAX`] characters;
    /// it filters [`SettingsView::rows`] and changes no selection, form or prompt.
    Search(String),
    /// A message of the History tab (task 027).
    History(HistoryMsg),
    /// A message of the `Toggle VPN shortcut` recorder (task 024).
    Hotkey(HotkeyMsg),
}

/// What the caller does after a message (closed list).
#[derive(Debug)]
pub enum SettingsEffect {
    /// Send this job to the worker.
    Run(Box<Job>),
    /// Close the window (drop the state).
    CloseWindow,
    /// Bring the window to the front and focus it (task 046: after a Profile is saved or
    /// duplicated).
    FocusWindow,
    /// Show the import file picker on the main thread; its answer comes back as
    /// `Import(FileChosen(_))`.
    ChooseFile,
    /// Send this request to the login-item worker (task 021).
    LoginItem(LoginItemRequest),
    /// Send this app-settings job to the Settings worker (task 022).
    App(AppJob),
    /// Ask for Location authorization on the main thread (task 023).
    RequestLocation,
    /// Read the current Wi-Fi name on a worker; the answer comes back as `CurrentSsid(_)`
    /// (task 023).
    ReadCurrentSsid,
    /// Open Privacy & Security → Location Services (task 023).
    OpenPrivacySettings,
    /// Send this request to the history worker (task 027).
    History(HistoryRequest),
    /// Probe this shortcut on the main thread (register, then unregister); the answer comes
    /// back as `Hotkey(Tried(_, _))` (task 024).
    TryHotkey(crate::hotkey::Shortcut),
}

/// The selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selected {
    /// A saved Profile.
    Existing(ProfileId),
    /// The unsaved new Profile.
    New,
}

/// The most characters [`SettingsMsg::Search`] keeps (task 045).
pub const SEARCH_MAX: usize = 64;

/// Whether `row` matches the search text `query` (task 045): an empty query matches every row;
/// otherwise the lowercased name or server contains the lowercased query.
#[must_use]
pub fn row_matches(row: &Row, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let q = query.to_lowercase();
    row.name.to_lowercase().contains(&q) || row.server.to_lowercase().contains(&q)
}

/// One list row.
#[derive(Clone, PartialEq, Eq)]
pub struct Row {
    /// The id.
    pub id: ProfileId,
    /// The name.
    pub name: String,
    /// Whether it is the active Profile (`• connected`).
    pub active: bool,
    /// Whether it is selected.
    pub selected: bool,
    /// Whether it is the Default Profile (`★`, task 022).
    pub default: bool,
    /// The saved server, as stored (task 045: the list's second line).
    pub server: String,
}

/// An open prompt as drawn.
#[derive(Clone, PartialEq, Eq)]
pub struct PromptView {
    /// The question.
    pub text: String,
    /// The buttons in order, with their labels.
    pub buttons: Vec<(PromptChoice, &'static str)>,
    /// The button Return clicks.
    pub default: PromptChoice,
}

/// The Authentication choice as the window draws it (task 020).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuthView {
    /// The choice shown.
    pub choice: Auth,
    /// `Single sign-on (browser)` can be chosen: the fields are enabled and the protocol is
    /// `AnyConnect`.
    pub sso_enabled: bool,
    /// [`text::SSO_ANYCONNECT_ONLY`] while the protocol isn't `AnyConnect`.
    pub note: Option<&'static str>,
}

/// A stored secret (task 042, closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretKind {
    /// The VPN password.
    Password,
    /// The TOTP secret.
    Totp,
}

/// How a secret's row is drawn (task 042, closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretRow {
    /// A secret is stored: `In Keychain` and `Change`; no field, nothing of the secret.
    InKeychain,
    /// The masked field; `cancel`: `Change` was clicked, so `Cancel` is drawn under it.
    Field {
        /// `Cancel` is drawn.
        cancel: bool,
    },
}

/// The Profile header (task 042). `Debug` leaves the name and the server out.
#[derive(Clone, PartialEq, Eq)]
pub struct HeaderView {
    /// The name as typed.
    pub name: String,
    /// The server as typed.
    pub server: String,
    /// The protocol chosen.
    pub protocol: Protocol,
}

/// What the window draws.
#[derive(Clone, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "one flag per control the task names"
)]
pub struct SettingsView {
    /// The list, sorted like the menu.
    pub rows: Vec<Row>,
    /// The selection.
    pub selected: Option<Selected>,
    /// Rows can be clicked.
    pub list: bool,
    /// `+`.
    pub add: bool,
    /// `Duplicate`.
    pub duplicate: bool,
    /// `Delete`.
    pub delete: bool,
    /// The text fields and the protocol drop-down.
    pub fields: bool,
    /// The Authentication choice (task 020).
    pub auth: AuthView,
    /// The password rows (`Remember password`, the password, `Forget password`) are drawn: the
    /// Authentication choice is `Password` (task 020). They are hidden for SSO.
    pub password_rows: bool,
    /// `Remember password`.
    pub remember: bool,
    /// The password field.
    pub password: bool,
    /// `Forget password`.
    pub forget: bool,
    /// The fingerprint's `Clear`.
    pub clear_fingerprint: bool,
    /// `Save`.
    pub save: bool,
    /// `Revert`.
    pub revert: bool,
    /// The tooltip of a disabled `+`.
    pub add_tooltip: Option<&'static str>,
    /// The tooltip of a disabled `Duplicate`.
    pub duplicate_tooltip: Option<&'static str>,
    /// The tooltip of a disabled `Delete`.
    pub delete_tooltip: Option<&'static str>,
    /// Inline errors.
    pub errors: Vec<(FormField, &'static str)>,
    /// The banner.
    pub banner: Option<String>,
    /// The note under the editor.
    pub note: Option<&'static str>,
    /// The open prompt.
    pub prompt: Option<PromptView>,
    /// The password row: `In Keychain` or the field (task 042; replaces the placeholder).
    pub password_row: SecretRow,
    /// The password's `Change` button is enabled (task 042).
    pub change_password: bool,
    /// The TOTP secret field (task 019; off for an SSO form, task 020).
    pub totp: bool,
    /// `Remove TOTP` (task 019; off for an SSO form, task 020).
    pub remove_totp: bool,
    /// The TOTP secret row: `In Keychain` or the field (task 042; replaces the placeholder).
    pub totp_row: SecretRow,
    /// The TOTP secret's `Change` button is enabled (task 042).
    pub change_totp: bool,
    /// The Profile header (task 042): the selected Profile's or draft's name, server and
    /// protocol as typed; `None` with no selection.
    pub header: Option<HeaderView>,
    /// The empty state (task 042): no Profile and no selection.
    pub empty: bool,
    /// `Import…`.
    pub import: bool,
    /// The tooltip of a disabled `Import…`.
    pub import_tooltip: Option<&'static str>,
    /// The import sheet, while it is open.
    pub sheet: Option<ImportView>,
    /// The General section (task 021).
    pub general: GeneralView,
    /// `Make Default` (task 022).
    pub make_default: bool,
    /// The General section's Connect on launch (task 022).
    pub launch: LaunchView,
    /// The General section's Show in Dock (task 046).
    pub dock: DockView,
    /// The saved Profile the list scrolls into view once per number (task 046: after a save or
    /// a duplicate); `None` before the first.
    pub reveal: Option<(ProfileId, u64)>,
    /// The Trusted networks section (task 023).
    pub trusted: TrustedView,
    /// The `Toggle VPN shortcut` recorder (task 024).
    pub hotkey: HotkeyView,
    /// The Routing choice shown (task 025); the `Only these networks` list is drawn only for
    /// `Only`.
    pub routing_mode: RoutingMode,
    /// `Add network` under `Only these networks` (task 025).
    pub add_include: bool,
    /// `Add network` under `Also route these networks` (task 025).
    pub add_extra: bool,
    /// The DNS choice shown (task 026); the two DNS lists and the help text are drawn only for
    /// `Custom`.
    pub dns_mode: DnsMode,
    /// `Add server` under `DNS servers` (task 026).
    pub add_dns_server: bool,
    /// `Add domain` under `Search domains` (task 026).
    pub add_search_domain: bool,
    /// `Kill switch` shown checked (task 032).
    pub kill_switch: bool,
    /// `Allow local network` shown checked (task 032).
    pub allow_lan: bool,
    /// `Kill switch` enabled: the fields are enabled (task 032).
    pub kill_switch_enabled: bool,
    /// `Allow local network` enabled: the fields are enabled and `Kill switch` is checked
    /// (task 032).
    pub allow_lan_enabled: bool,
    /// The sidebar's section and the History section (tasks 027, 042).
    pub history: HistoryView,
    /// The General section's `Command-line tool` row (task 036): the `ln -s` command, or `None`
    /// outside an app bundle (the row then shows [`text::CLI_TOOL_NOTE`] and no `Copy`).
    pub cli_command: Option<String>,
    /// The Profile list's search text (task 045); [`SettingsView::rows`] holds only the rows
    /// it matches ([`row_matches`]).
    pub search: String,
    /// The number of Profiles, matched or not (task 045).
    pub total: usize,
    /// The selected saved Profile's `reconnect_timeout_secs` (task 045: the Reconnect policy
    /// card); `None` when unset, for a draft or with no selection.
    pub reconnect_timeout: Option<u16>,
}

impl SettingsView {
    /// The inline error of `field`.
    #[must_use]
    pub fn error(&self, field: FormField) -> Option<&'static str> {
        self.errors
            .iter()
            .find(|(f, _)| *f == field)
            .map(|(_, t)| *t)
    }
}

impl fmt::Debug for HeaderView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HeaderView")
            .field("protocol", &self.protocol)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for SettingsView {
    /// Prints the flags; names, the banner and the prompt text are left out.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SettingsView")
            .field("rows", &self.rows.len())
            .field("selected", &self.selected)
            .field("add", &self.add)
            .field("duplicate", &self.duplicate)
            .field("delete", &self.delete)
            .field("fields", &self.fields)
            .field("auth", &self.auth)
            .field("save", &self.save)
            .field("errors", &self.errors)
            .field("prompt", &self.prompt.is_some())
            .field("sheet", &self.sheet)
            .field("general", &self.general)
            .finish_non_exhaustive()
    }
}

/// The Settings window's one state value. See the module docs.
pub struct SettingsState {
    profiles: Vec<Profile>,
    active: Option<ProfileId>,
    read_only: Option<ReadOnlyCause>,
    selected: Option<Selected>,
    form: FormBuffers,
    baseline: Fields,
    baseline_remember: bool,
    status: PasswordStatus,
    totp_status: TotpStatus,
    errors: Vec<(FormField, &'static str)>,
    banner: Option<String>,
    prompt: Option<Prompt>,
    busy: bool,
    after_save: Option<After>,
    import: Option<ImportSheet>,
    login: LoginItemModel,
    defaults: DefaultSection,
    dock: DockSection,
    reveal: Option<(ProfileId, u64)>,
    trusted: TrustedSection,
    history: HistoryTab,
    hotkey: HotkeySection,
    cli_command: Option<String>,
    search: String,
}

impl fmt::Debug for SettingsState {
    /// Prints ids, flags and kinds only; no name, username, server or password.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SettingsState")
            .field("profiles", &self.profiles)
            .field("active", &self.active)
            .field("read_only", &self.read_only.is_some())
            .field("selected", &self.selected)
            .field("form", &self.form)
            .field("status", &self.status)
            .field("totp_status", &self.totp_status)
            .field("errors", &self.errors)
            .field("prompt", &self.prompt)
            .field("busy", &self.busy)
            .field("import", &self.import)
            .field("login", &self.login)
            .finish_non_exhaustive()
    }
}

/// `"New Profile"`, then `"New Profile 2"`, … the first whose case-folded key no Profile uses.
fn new_profile_name(list: &[Profile]) -> String {
    let taken = |name: &str| {
        let key = name.to_lowercase();
        list.iter().any(|p| p.fields().name().key() == key)
    };
    (1..=MAX_PROFILES + 1)
        .map(|n| {
            if n == 1 {
                text::NEW_PROFILE.to_owned()
            } else {
                format!("{} {n}", text::NEW_PROFILE)
            }
        })
        .find(|name| !taken(name))
        .unwrap_or_else(|| text::NEW_PROFILE.to_owned())
}

/// `true` when `msg` passes the busy allow-list.
const fn busy_passes(msg: &SettingsMsg) -> bool {
    match msg {
        SettingsMsg::Worker(_)
        | SettingsMsg::Active(_)
        | SettingsMsg::CloseRequested
        | SettingsMsg::Answer(PromptChoice::Cancel | PromptChoice::Discard)
        | SettingsMsg::SetOpenAtLogin(_)
        | SettingsMsg::OpenLoginItems
        | SettingsMsg::LoginItemDone(_)
        | SettingsMsg::Shown
        | SettingsMsg::SetConnectOnLaunch(_)
        | SettingsMsg::SetShowInDock(_)
        | SettingsMsg::App(_)
        | SettingsMsg::Trusted(_)
        | SettingsMsg::Location(_)
        | SettingsMsg::CurrentSsid(_)
        | SettingsMsg::Tab(_)
        | SettingsMsg::Search(_)
        | SettingsMsg::History(_)
        | SettingsMsg::Hotkey(_) => true,
        SettingsMsg::OpenImport
        | SettingsMsg::MakeDefault
        | SettingsMsg::Import(_)
        | SettingsMsg::Select(_)
        | SettingsMsg::Add
        | SettingsMsg::Duplicate
        | SettingsMsg::DeleteClicked
        | SettingsMsg::ForgetClicked
        | SettingsMsg::RemoveTotpClicked
        | SettingsMsg::ClearFingerprint
        | SettingsMsg::SetRemember(_)
        | SettingsMsg::ChangeSecret(_)
        | SettingsMsg::CancelChange(_)
        | SettingsMsg::SetProtocol(_)
        | SettingsMsg::SetAuth(_)
        | SettingsMsg::SetRoutingMode(_)
        | SettingsMsg::AddNetwork(_)
        | SettingsMsg::RemoveNetwork(..)
        | SettingsMsg::SetDnsMode(_)
        | SettingsMsg::AddDnsEntry(_)
        | SettingsMsg::RemoveDnsEntry(..)
        | SettingsMsg::SetKillSwitch(_)
        | SettingsMsg::SetAllowLan(_)
        | SettingsMsg::Save
        | SettingsMsg::Revert
        | SettingsMsg::Answer(PromptChoice::Save | PromptChoice::Confirm) => false,
    }
}

/// `true` when `msg` passes the read-only allow-list.
const fn read_only_passes(msg: &SettingsMsg) -> bool {
    match msg {
        SettingsMsg::Select(_)
        | SettingsMsg::CloseRequested
        | SettingsMsg::Answer(PromptChoice::Cancel | PromptChoice::Discard)
        | SettingsMsg::Worker(_)
        | SettingsMsg::Active(_)
        | SettingsMsg::Import(ImportMsg::Cancel)
        | SettingsMsg::SetOpenAtLogin(_)
        | SettingsMsg::OpenLoginItems
        | SettingsMsg::LoginItemDone(_)
        | SettingsMsg::Shown
        | SettingsMsg::SetConnectOnLaunch(_)
        | SettingsMsg::SetShowInDock(_)
        | SettingsMsg::App(_)
        | SettingsMsg::Trusted(_)
        | SettingsMsg::Location(_)
        | SettingsMsg::CurrentSsid(_)
        | SettingsMsg::Tab(_)
        | SettingsMsg::Search(_)
        | SettingsMsg::History(_)
        | SettingsMsg::Hotkey(_) => true,
        SettingsMsg::OpenImport
        | SettingsMsg::MakeDefault
        | SettingsMsg::Import(
            ImportMsg::ChooseFile
            | ImportMsg::FileChosen(_)
            | ImportMsg::Find
            | ImportMsg::Read
            | ImportMsg::Toggle(..)
            | ImportMsg::Import,
        )
        | SettingsMsg::Add
        | SettingsMsg::Duplicate
        | SettingsMsg::DeleteClicked
        | SettingsMsg::ForgetClicked
        | SettingsMsg::RemoveTotpClicked
        | SettingsMsg::ClearFingerprint
        | SettingsMsg::SetRemember(_)
        | SettingsMsg::ChangeSecret(_)
        | SettingsMsg::CancelChange(_)
        | SettingsMsg::SetProtocol(_)
        | SettingsMsg::SetAuth(_)
        | SettingsMsg::SetRoutingMode(_)
        | SettingsMsg::AddNetwork(_)
        | SettingsMsg::RemoveNetwork(..)
        | SettingsMsg::SetDnsMode(_)
        | SettingsMsg::AddDnsEntry(_)
        | SettingsMsg::RemoveDnsEntry(..)
        | SettingsMsg::SetKillSwitch(_)
        | SettingsMsg::SetAllowLan(_)
        | SettingsMsg::Save
        | SettingsMsg::Revert
        | SettingsMsg::Answer(PromptChoice::Save | PromptChoice::Confirm) => false,
    }
}

/// `true` when `msg` passes the open-prompt allow-list.
const fn prompt_passes(msg: &SettingsMsg) -> bool {
    match msg {
        SettingsMsg::Answer(_)
        | SettingsMsg::Worker(_)
        | SettingsMsg::Active(_)
        | SettingsMsg::LoginItemDone(_)
        | SettingsMsg::Shown
        | SettingsMsg::App(_)
        | SettingsMsg::History(HistoryMsg::Done(_))
        | SettingsMsg::Location(_)
        | SettingsMsg::CurrentSsid(_)
        | SettingsMsg::Hotkey(HotkeyMsg::Status(_)) => true,
        SettingsMsg::Tab(_)
        | SettingsMsg::Search(_)
        | SettingsMsg::Hotkey(
            HotkeyMsg::Record | HotkeyMsg::Key(_) | HotkeyMsg::Tried(..) | HotkeyMsg::Clear,
        )
        | SettingsMsg::History(
            HistoryMsg::ClearClicked | HistoryMsg::ConfirmClear | HistoryMsg::CancelClear,
        )
        | SettingsMsg::OpenImport
        | SettingsMsg::MakeDefault
        | SettingsMsg::SetConnectOnLaunch(_)
        | SettingsMsg::SetShowInDock(_)
        | SettingsMsg::Trusted(_)
        | SettingsMsg::Import(_)
        | SettingsMsg::Select(_)
        | SettingsMsg::Add
        | SettingsMsg::Duplicate
        | SettingsMsg::DeleteClicked
        | SettingsMsg::ForgetClicked
        | SettingsMsg::RemoveTotpClicked
        | SettingsMsg::ClearFingerprint
        | SettingsMsg::SetRemember(_)
        | SettingsMsg::ChangeSecret(_)
        | SettingsMsg::CancelChange(_)
        | SettingsMsg::SetProtocol(_)
        | SettingsMsg::SetAuth(_)
        | SettingsMsg::SetRoutingMode(_)
        | SettingsMsg::AddNetwork(_)
        | SettingsMsg::RemoveNetwork(..)
        | SettingsMsg::SetDnsMode(_)
        | SettingsMsg::AddDnsEntry(_)
        | SettingsMsg::RemoveDnsEntry(..)
        | SettingsMsg::SetKillSwitch(_)
        | SettingsMsg::SetAllowLan(_)
        | SettingsMsg::Save
        | SettingsMsg::Revert
        | SettingsMsg::CloseRequested
        | SettingsMsg::SetOpenAtLogin(_)
        | SettingsMsg::OpenLoginItems => false,
    }
}

/// `true` when `msg` passes the import-sheet allow-list.
const fn sheet_passes(msg: &SettingsMsg) -> bool {
    match msg {
        SettingsMsg::Import(_)
        | SettingsMsg::Worker(_)
        | SettingsMsg::Active(_)
        | SettingsMsg::LoginItemDone(_)
        | SettingsMsg::Shown
        | SettingsMsg::App(_)
        | SettingsMsg::History(HistoryMsg::Done(_))
        | SettingsMsg::Location(_)
        | SettingsMsg::CurrentSsid(_)
        | SettingsMsg::Hotkey(HotkeyMsg::Status(_)) => true,
        SettingsMsg::Tab(_)
        | SettingsMsg::Search(_)
        | SettingsMsg::Hotkey(
            HotkeyMsg::Record | HotkeyMsg::Key(_) | HotkeyMsg::Tried(..) | HotkeyMsg::Clear,
        )
        | SettingsMsg::MakeDefault
        | SettingsMsg::SetConnectOnLaunch(_)
        | SettingsMsg::SetShowInDock(_)
        | SettingsMsg::Trusted(_)
        | SettingsMsg::History(
            HistoryMsg::ClearClicked | HistoryMsg::ConfirmClear | HistoryMsg::CancelClear,
        )
        | SettingsMsg::OpenImport
        | SettingsMsg::SetOpenAtLogin(_)
        | SettingsMsg::OpenLoginItems
        | SettingsMsg::Select(_)
        | SettingsMsg::Add
        | SettingsMsg::Duplicate
        | SettingsMsg::DeleteClicked
        | SettingsMsg::ForgetClicked
        | SettingsMsg::RemoveTotpClicked
        | SettingsMsg::ClearFingerprint
        | SettingsMsg::SetRemember(_)
        | SettingsMsg::ChangeSecret(_)
        | SettingsMsg::CancelChange(_)
        | SettingsMsg::SetProtocol(_)
        | SettingsMsg::SetAuth(_)
        | SettingsMsg::SetRoutingMode(_)
        | SettingsMsg::AddNetwork(_)
        | SettingsMsg::RemoveNetwork(..)
        | SettingsMsg::SetDnsMode(_)
        | SettingsMsg::AddDnsEntry(_)
        | SettingsMsg::RemoveDnsEntry(..)
        | SettingsMsg::SetKillSwitch(_)
        | SettingsMsg::SetAllowLan(_)
        | SettingsMsg::Save
        | SettingsMsg::Revert
        | SettingsMsg::CloseRequested
        | SettingsMsg::Answer(_) => false,
    }
}

/// Whether `msg` ends a running recording of the `Toggle VPN shortcut` recorder (task 024):
/// every message except the recorder's own key, probe and status messages and the messages no
/// user input makes (`Worker`, `Active`, `App`, `LoginItemDone`, `Shown`, `Location`, `CurrentSsid`,
/// `History(Done)`).
const fn ends_recording(msg: &SettingsMsg) -> bool {
    match msg {
        SettingsMsg::Hotkey(HotkeyMsg::Key(_) | HotkeyMsg::Tried(..) | HotkeyMsg::Status(_))
        | SettingsMsg::Worker(_)
        | SettingsMsg::Active(_)
        | SettingsMsg::App(_)
        | SettingsMsg::LoginItemDone(_)
        | SettingsMsg::Shown
        | SettingsMsg::Location(_)
        | SettingsMsg::CurrentSsid(_)
        | SettingsMsg::History(HistoryMsg::Done(_)) => false,
        SettingsMsg::Hotkey(HotkeyMsg::Record | HotkeyMsg::Clear)
        | SettingsMsg::History(
            HistoryMsg::ClearClicked | HistoryMsg::ConfirmClear | HistoryMsg::CancelClear,
        )
        | SettingsMsg::Tab(_)
        | SettingsMsg::Search(_)
        | SettingsMsg::Trusted(_)
        | SettingsMsg::MakeDefault
        | SettingsMsg::SetConnectOnLaunch(_)
        | SettingsMsg::SetShowInDock(_)
        | SettingsMsg::OpenImport
        | SettingsMsg::Import(_)
        | SettingsMsg::SetOpenAtLogin(_)
        | SettingsMsg::OpenLoginItems
        | SettingsMsg::Select(_)
        | SettingsMsg::Add
        | SettingsMsg::Duplicate
        | SettingsMsg::DeleteClicked
        | SettingsMsg::ForgetClicked
        | SettingsMsg::RemoveTotpClicked
        | SettingsMsg::ClearFingerprint
        | SettingsMsg::SetRemember(_)
        | SettingsMsg::ChangeSecret(_)
        | SettingsMsg::CancelChange(_)
        | SettingsMsg::SetProtocol(_)
        | SettingsMsg::SetAuth(_)
        | SettingsMsg::SetRoutingMode(_)
        | SettingsMsg::AddNetwork(_)
        | SettingsMsg::RemoveNetwork(..)
        | SettingsMsg::SetDnsMode(_)
        | SettingsMsg::AddDnsEntry(_)
        | SettingsMsg::RemoveDnsEntry(..)
        | SettingsMsg::SetKillSwitch(_)
        | SettingsMsg::SetAllowLan(_)
        | SettingsMsg::Save
        | SettingsMsg::Revert
        | SettingsMsg::CloseRequested
        | SettingsMsg::Answer(_) => true,
    }
}

/// `true` when `msg` passes the History confirm's allow-list (task 027).
const fn confirm_passes(msg: &SettingsMsg) -> bool {
    match msg {
        SettingsMsg::History(
            HistoryMsg::ConfirmClear | HistoryMsg::CancelClear | HistoryMsg::Done(_),
        )
        | SettingsMsg::Worker(_)
        | SettingsMsg::Active(_)
        | SettingsMsg::LoginItemDone(_)
        | SettingsMsg::Shown
        | SettingsMsg::App(_)
        | SettingsMsg::Location(_)
        | SettingsMsg::CurrentSsid(_)
        | SettingsMsg::Hotkey(HotkeyMsg::Status(_)) => true,
        SettingsMsg::History(HistoryMsg::ClearClicked)
        | SettingsMsg::Hotkey(
            HotkeyMsg::Record | HotkeyMsg::Key(_) | HotkeyMsg::Tried(..) | HotkeyMsg::Clear,
        )
        | SettingsMsg::MakeDefault
        | SettingsMsg::SetConnectOnLaunch(_)
        | SettingsMsg::SetShowInDock(_)
        | SettingsMsg::Trusted(_)
        | SettingsMsg::Tab(_)
        | SettingsMsg::Search(_)
        | SettingsMsg::OpenImport
        | SettingsMsg::Import(_)
        | SettingsMsg::SetOpenAtLogin(_)
        | SettingsMsg::OpenLoginItems
        | SettingsMsg::Select(_)
        | SettingsMsg::Add
        | SettingsMsg::Duplicate
        | SettingsMsg::DeleteClicked
        | SettingsMsg::ForgetClicked
        | SettingsMsg::RemoveTotpClicked
        | SettingsMsg::ClearFingerprint
        | SettingsMsg::SetRemember(_)
        | SettingsMsg::ChangeSecret(_)
        | SettingsMsg::CancelChange(_)
        | SettingsMsg::SetProtocol(_)
        | SettingsMsg::SetAuth(_)
        | SettingsMsg::SetRoutingMode(_)
        | SettingsMsg::AddNetwork(_)
        | SettingsMsg::RemoveNetwork(..)
        | SettingsMsg::SetDnsMode(_)
        | SettingsMsg::AddDnsEntry(_)
        | SettingsMsg::RemoveDnsEntry(..)
        | SettingsMsg::SetKillSwitch(_)
        | SettingsMsg::SetAllowLan(_)
        | SettingsMsg::Save
        | SettingsMsg::Revert
        | SettingsMsg::CloseRequested
        | SettingsMsg::Answer(_) => false,
    }
}

impl SettingsState {
    /// A state over `profiles` (the menu's list) with the active Profile; its effects are the
    /// `Load` job (the window re-reads the file when it opens) and the login item's status read.
    #[must_use]
    pub fn new(profiles: Vec<Profile>, active: Option<ProfileId>) -> (Self, Vec<SettingsEffect>) {
        let (login, read) = LoginItemModel::new();
        let mut state = Self {
            profiles: Vec::new(),
            active,
            read_only: None,
            selected: None,
            form: FormBuffers::default(),
            baseline: Fields::default(),
            baseline_remember: false,
            status: PasswordStatus::NotStored,
            totp_status: TotpStatus::NotStored,
            errors: Vec::new(),
            banner: None,
            prompt: None,
            busy: true,
            after_save: None,
            import: None,
            login,
            defaults: DefaultSection::default(),
            dock: DockSection::default(),
            reveal: None,
            trusted: TrustedSection::default(),
            history: HistoryTab::new(),
            hotkey: HotkeySection::default(),
            cli_command: None,
            search: String::new(),
        };
        state.set_list(profiles);
        (
            state,
            vec![
                SettingsEffect::Run(Box::new(Job::Load)),
                SettingsEffect::LoginItem(read),
            ],
        )
    }

    fn set_list(&mut self, mut list: Vec<Profile>) {
        list.sort_by(|a, b| {
            a.fields()
                .name()
                .key()
                .cmp(&b.fields().name().key())
                .then(a.id().cmp(&b.id()))
        });
        self.profiles = list;
    }

    fn profile(&self, id: ProfileId) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id() == id)
    }

    fn selected_id(&self) -> Option<ProfileId> {
        match self.selected {
            Some(Selected::Existing(id)) => Some(id),
            Some(Selected::New) | None => None,
        }
    }

    /// Whether the editor differs from its baseline (a typed password counts).
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        self.selected.is_some()
            && (self.form.fields != self.baseline
                || self.form.remember != self.baseline_remember
                || !self.form.password.is_empty()
                || !self.form.totp.is_empty())
    }

    /// Whether a job is in flight.
    #[must_use]
    pub const fn is_busy(&self) -> bool {
        self.busy
    }

    /// The open prompt.
    #[must_use]
    pub const fn prompt(&self) -> Option<Prompt> {
        self.prompt
    }

    /// Whether an unsaved-changes prompt opened now offers `Save` (no job running, writable).
    fn can_save(&self) -> bool {
        !self.busy && self.read_only.is_none()
    }

    fn editable(&self) -> bool {
        self.read_only.is_none() && !self.busy && self.prompt.is_none() && self.import.is_none()
    }

    /// The import sheet, while it is open.
    #[must_use]
    pub const fn import_sheet(&self) -> Option<&ImportSheet> {
        self.import.as_ref()
    }

    /// The import sheet's buffers as the renderer gets them (editable only while no job runs),
    /// while the sheet is open.
    pub fn import_edit(&mut self) -> Option<ImportEdit<'_>> {
        let controls = !self.busy;
        self.import.as_mut().map(|s| s.edit(controls))
    }

    fn fields_enabled(&self) -> bool {
        self.editable() && self.selected.is_some()
    }

    /// The editor's buffers (read).
    #[must_use]
    pub const fn form(&self) -> &FormBuffers {
        &self.form
    }

    /// The editor's buffers as the renderer gets them ([`FormEdit`]): the text fields are
    /// editable only while the view's `fields` flag is on, the password only while its
    /// `password` flag is on, the TOTP secret only while its `totp` flag is on (the same
    /// functions decide both); the import sheet's buffers
    /// (while it is open) only while no job runs.
    pub fn edit(&mut self) -> FormEdit<'_> {
        let fields = self.fields_enabled();
        let password = self.password_enabled();
        let totp = self.password_rows();
        let controls = !self.busy;
        let mut edit = FormEdit::new(&mut self.form, fields, password, totp);
        edit.import = self.import.as_mut().map(|s| s.edit(controls));
        edit
    }

    fn password_enabled(&self) -> bool {
        self.password_rows() && self.form.remember
    }

    /// Whether `Change` acts on `kind` (task 042; closed allow-list): the password while its
    /// field would be editable (`password_enabled`) and a password is `Stored`; the TOTP secret
    /// while the password rows are enabled and a TOTP secret is `Stored`. Every other state:
    /// `false`.
    fn can_change(&self, kind: SecretKind) -> bool {
        match kind {
            SecretKind::Password => {
                self.password_enabled() && self.status == PasswordStatus::Stored
            }
            SecretKind::Totp => self.password_rows() && self.totp_status == TotpStatus::Stored,
        }
    }

    /// `Change` / `Cancel` on a secret row (task 042): `Change` sets the flag while
    /// [`Self::can_change`] allows it; `Cancel` clears what was typed and the flag while the
    /// flag is set; every other message, and each of these outside its condition, does nothing.
    fn on_secret_row(&mut self, msg: &SettingsMsg) {
        match *msg {
            SettingsMsg::ChangeSecret(kind) if self.can_change(kind) => match kind {
                SecretKind::Password => self.form.change_password = true,
                SecretKind::Totp => self.form.change_totp = true,
            },
            SettingsMsg::CancelChange(SecretKind::Password) if self.form.change_password => {
                self.form.clear_password();
            }
            SettingsMsg::CancelChange(SecretKind::Totp) if self.form.change_totp => {
                self.form.clear_totp();
            }
            _ => {}
        }
    }

    /// The row a stored secret is drawn as (task 042).
    const fn secret_row(stored: bool, changing: bool) -> SecretRow {
        if changing {
            SecretRow::Field { cancel: true }
        } else if stored {
            SecretRow::InKeychain
        } else {
            SecretRow::Field { cancel: false }
        }
    }

    /// `SetProtocol`: a protocol other than `AnyConnect` also sets the choice back to
    /// `Password` (task 020).
    fn set_protocol(&mut self, p: Protocol) {
        if self.fields_enabled() {
            self.form.fields.protocol = p;
            if p != Protocol::Anyconnect {
                self.form.fields.auth = Auth::Password;
            }
        }
    }

    /// `SetAuth` (task 020): `Sso` only with `AnyConnect`; choosing it clears a typed password.
    fn set_auth(&mut self, a: Auth) {
        if self.fields_enabled()
            && (a == Auth::Password || self.form.fields.protocol == Protocol::Anyconnect)
        {
            self.form.fields.auth = a;
            if a == Auth::Sso {
                self.form.clear_password();
                self.form.clear_totp();
            }
        }
    }

    /// The Routing section's messages (task 025): `SetRoutingMode` while the fields are enabled;
    /// `AddNetwork` while [`Self::add_network_enabled`]; `RemoveNetwork` of an existing row while
    /// the fields are enabled (it clears the inline errors). Every other message does nothing.
    fn on_routing(&mut self, msg: &SettingsMsg) {
        match *msg {
            SettingsMsg::SetRoutingMode(m) if self.fields_enabled() => {
                self.form.fields.routing_mode = m;
            }
            SettingsMsg::AddNetwork(list) if self.add_network_enabled(list) => {
                self.route_list(list).push(String::new());
            }
            SettingsMsg::RemoveNetwork(list, i)
                if self.fields_enabled() && i < self.route_rows(list).len() =>
            {
                self.route_list(list).remove(i);
                self.errors.clear();
            }
            _ => {}
        }
    }

    /// The Routing (task 025) and DNS (task 026) messages: each handler acts only on its own
    /// section's messages. No effect.
    fn on_lists(&mut self, msg: &SettingsMsg) -> Vec<SettingsEffect> {
        self.on_routing(msg);
        self.on_dns(msg);
        self.on_kill_switch(msg);
        Vec::new()
    }

    /// The kill-switch toggles (task 032): `SetKillSwitch` and `SetAllowLan` while the fields
    /// are enabled. Every other message does nothing.
    fn on_kill_switch(&mut self, msg: &SettingsMsg) {
        match *msg {
            SettingsMsg::SetKillSwitch(on) if self.fields_enabled() => {
                self.form.fields.kill_switch = on;
            }
            SettingsMsg::SetAllowLan(on) if self.fields_enabled() => {
                self.form.fields.allow_lan = on;
            }
            _ => {}
        }
    }

    /// The DNS section's messages (task 026): `SetDnsMode` while the fields are enabled;
    /// `AddDnsEntry` while [`Self::add_dns_enabled`]; `RemoveDnsEntry` of an existing row while
    /// the fields are enabled (it clears the inline errors). Every other message does nothing.
    fn on_dns(&mut self, msg: &SettingsMsg) {
        match *msg {
            SettingsMsg::SetDnsMode(m) if self.fields_enabled() => {
                self.form.fields.dns_mode = m;
            }
            SettingsMsg::AddDnsEntry(list) if self.add_dns_enabled(list) => {
                self.dns_list(list).push(String::new());
            }
            SettingsMsg::RemoveDnsEntry(list, i)
                if self.fields_enabled() && i < self.dns_list(list).len() =>
            {
                self.dns_list(list).remove(i);
                self.errors.clear();
            }
            _ => {}
        }
    }

    /// The rows of the DNS `list` (task 026).
    fn dns_list(&mut self, list: DnsList) -> &mut Vec<String> {
        match list {
            DnsList::Servers => &mut self.form.fields.dns_servers,
            DnsList::SearchDomains => &mut self.form.fields.search_domains,
        }
    }

    /// `Add server` / `Add domain` under `list`: the fields are enabled, the choice is `Custom`
    /// (the lists are shown only then) and the list holds fewer rows than its cap (task 026).
    fn add_dns_enabled(&self, list: DnsList) -> bool {
        let f = &self.form.fields;
        let rows = match list {
            DnsList::Servers => f.dns_servers.len(),
            DnsList::SearchDomains => f.search_domains.len(),
        };
        self.fields_enabled() && f.dns_mode == DnsMode::Custom && rows < list.max()
    }

    /// The rows of `list` (task 025), read only.
    fn route_rows(&self, list: RouteList) -> &[String] {
        match list {
            RouteList::Include => &self.form.fields.include,
            RouteList::Extra => &self.form.fields.extra,
        }
    }

    /// The rows of `list` (task 025).
    fn route_list(&mut self, list: RouteList) -> &mut Vec<String> {
        match list {
            RouteList::Include => &mut self.form.fields.include,
            RouteList::Extra => &mut self.form.fields.extra,
        }
    }

    /// `Add network` under `list`: the fields are enabled, the list is shown (`Only these
    /// networks` only in `Only` mode) and holds fewer than 64 rows (task 025).
    fn add_network_enabled(&self, list: RouteList) -> bool {
        let f = &self.form.fields;
        self.fields_enabled()
            && match list {
                RouteList::Include => {
                    f.routing_mode == RoutingMode::Only && f.include.len() < MAX_ROUTES
                }
                RouteList::Extra => f.extra.len() < MAX_ROUTES,
            }
    }

    /// `Forget password`: a selected saved Profile with a password status other than
    /// `NotStored`, editable, whose choice is `Password` (task 020).
    fn forget_enabled(&self) -> bool {
        self.editable()
            && self.selected_id().is_some()
            && self.form.fields.auth == Auth::Password
            && self.status != PasswordStatus::NotStored
    }

    /// The Authentication choice as the window draws it (task 020).
    fn auth_view(&self) -> AuthView {
        let anyconnect = self.form.fields.protocol == Protocol::Anyconnect;
        AuthView {
            choice: self.form.fields.auth,
            sso_enabled: self.fields_enabled() && anyconnect,
            note: (!anyconnect).then_some(text::SSO_ANYCONNECT_ONLY),
        }
    }

    /// The password rows (`Remember password`, the password, `Forget password`) and 019's TOTP
    /// rows (the TOTP secret, `Remove TOTP`) are shown and enabled only while the fields are and
    /// the Authentication choice is `Password` (task 020).
    fn password_rows(&self) -> bool {
        self.fields_enabled() && self.form.fields.auth == Auth::Password
    }

    /// `Remove TOTP`: a selected saved Profile with a TOTP status other than `NotStored`,
    /// editable, whose choice is `Password` (task 020).
    fn remove_totp_enabled(&self) -> bool {
        self.editable()
            && self.selected_id().is_some()
            && self.form.fields.auth == Auth::Password
            && self.totp_status != TotpStatus::NotStored
    }

    /// `Forget password`: asks to confirm while a password may be stored and the Authentication
    /// choice is `Password`.
    fn on_forget_clicked(&mut self) {
        if let Some(id) = self.selected_id()
            && self.form.fields.auth == Auth::Password
            && self.status != PasswordStatus::NotStored
        {
            self.prompt = Some(Prompt::ConfirmForget(id));
        }
    }

    /// `Remove TOTP` (task 019; off for an SSO form, task 020). asks to confirm while a TOTP secret may be stored and the
    /// Authentication choice is `Password` (task 020).
    fn on_remove_totp_clicked(&mut self) {
        if let Some(id) = self.selected_id()
            && self.remove_totp_enabled()
        {
            self.prompt = Some(Prompt::ConfirmRemoveTotp(id));
        }
    }

    /// `Delete…`: asks to confirm the selected Profile's deletion unless it is the active one.
    fn on_delete_clicked(&mut self) {
        if let Some(id) = self.selected_id()
            && self.active != Some(id)
        {
            self.prompt = Some(Prompt::ConfirmDelete(id));
        }
    }

    /// `true` when a filter of the module docs' table refuses `msg` (the intersection).
    fn filtered(&self, msg: &SettingsMsg) -> bool {
        (self.busy && !busy_passes(msg))
            || (self.read_only.is_some() && !read_only_passes(msg))
            || (self.prompt.is_some() && !prompt_passes(msg))
            || (self.import.is_some() && !sheet_passes(msg))
            || (self.history.confirm_open() && !confirm_passes(msg))
    }

    /// The close button: the Unsaved prompt while the form is dirty, else `CloseWindow`.
    fn on_close_requested(&mut self) -> Vec<SettingsEffect> {
        if self.is_dirty() {
            self.prompt = Some(Prompt::Unsaved {
                then: After::Close,
                can_save: self.can_save(),
            });
            Vec::new()
        } else {
            vec![SettingsEffect::CloseWindow]
        }
    }

    /// Applies `msg` (filtered by the module's allow-lists) and returns the effects.
    pub fn update(&mut self, msg: SettingsMsg) -> Vec<SettingsEffect> {
        if self.filtered(&msg) {
            return Vec::new();
        }
        if ends_recording(&msg) {
            self.hotkey.cancel();
        }
        match msg {
            SettingsMsg::Select(id) => self.on_select(id),
            SettingsMsg::Add => self.on_add(),
            SettingsMsg::Duplicate => self.on_duplicate(),
            SettingsMsg::DeleteClicked => {
                self.on_delete_clicked();
                Vec::new()
            }
            SettingsMsg::ForgetClicked => {
                self.on_forget_clicked();
                Vec::new()
            }
            SettingsMsg::RemoveTotpClicked => {
                self.on_remove_totp_clicked();
                Vec::new()
            }
            SettingsMsg::ClearFingerprint => {
                if self.fields_enabled() {
                    self.form.fields.fingerprint = None;
                }
                Vec::new()
            }
            SettingsMsg::SetRemember(on) => {
                if self.fields_enabled() {
                    self.form.remember = on;
                    if !on {
                        self.form.clear_password();
                    }
                }
                Vec::new()
            }
            m @ (SettingsMsg::ChangeSecret(_) | SettingsMsg::CancelChange(_)) => {
                self.on_secret_row(&m);
                Vec::new()
            }
            SettingsMsg::SetProtocol(p) => {
                self.set_protocol(p);
                Vec::new()
            }
            SettingsMsg::SetAuth(a) => {
                self.set_auth(a);
                Vec::new()
            }
            m @ (SettingsMsg::SetRoutingMode(_)
            | SettingsMsg::AddNetwork(_)
            | SettingsMsg::RemoveNetwork(..)
            | SettingsMsg::SetDnsMode(_)
            | SettingsMsg::AddDnsEntry(_)
            | SettingsMsg::RemoveDnsEntry(..)
            | SettingsMsg::SetKillSwitch(_)
            | SettingsMsg::SetAllowLan(_)) => self.on_lists(&m),
            SettingsMsg::Save => {
                if self.fields_enabled() && self.is_dirty() {
                    self.save(None)
                } else {
                    Vec::new()
                }
            }
            SettingsMsg::Revert => {
                if self.fields_enabled() {
                    self.revert();
                }
                Vec::new()
            }
            SettingsMsg::CloseRequested => self.on_close_requested(),
            SettingsMsg::Answer(choice) => self.on_answer(choice),
            SettingsMsg::Worker(result) => self.on_result(result),
            SettingsMsg::Active(active) => {
                self.active = active;
                Vec::new()
            }
            SettingsMsg::SetOpenAtLogin(on) => login_effect(self.login.on_set(on)),
            SettingsMsg::OpenLoginItems => login_effect(self.login.on_open_login_items()),
            SettingsMsg::LoginItemDone(r) => login_effect(self.login.on_result(r)),
            SettingsMsg::Shown => login_effect(self.login.on_show()),
            SettingsMsg::MakeDefault | SettingsMsg::SetConnectOnLaunch(_) | SettingsMsg::App(_) => {
                self.on_defaults(msg)
            }
            SettingsMsg::SetShowInDock(on) => app_effect(self.dock.on_set(on)),
            SettingsMsg::OpenImport => {
                if self.editable() && self.profiles.len() < MAX_PROFILES {
                    self.import = Some(ImportSheet::new());
                    self.banner = None;
                }
                Vec::new()
            }
            SettingsMsg::Import(msg) => self.on_import(msg),
            m @ (SettingsMsg::Tab(_) | SettingsMsg::Search(_)) => self.on_tab_or_search(m),
            m @ SettingsMsg::History(_) => self.on_history(m),
            m @ (SettingsMsg::Trusted(_)
            | SettingsMsg::Location(_)
            | SettingsMsg::CurrentSsid(_)) => self.on_trusted(m),
            SettingsMsg::Hotkey(m) => self.hotkey.update(m),
        }
    }

    /// Whether the `Toggle VPN shortcut` recorder records (task 024).
    #[must_use]
    pub const fn hotkey_recording(&self) -> bool {
        self.hotkey.recording()
    }

    /// The Trusted networks messages (task 023); every other message → no effect.
    fn on_trusted(&mut self, msg: SettingsMsg) -> Vec<SettingsEffect> {
        match msg {
            SettingsMsg::Trusted(msg) => self.trusted.update(msg),
            SettingsMsg::Location(auth) => {
                self.trusted.on_location(auth);
                Vec::new()
            }
            SettingsMsg::CurrentSsid(current) => self.trusted.on_current(current),
            _ => Vec::new(),
        }
    }

    /// A tab or History message (task 027).
    fn on_history(&mut self, msg: SettingsMsg) -> Vec<SettingsEffect> {
        let req = match msg {
            SettingsMsg::Tab(tab) => self.history.on_tab(tab),
            SettingsMsg::History(m) => self.history.update(m),
            _ => None,
        };
        req.map(SettingsEffect::History).into_iter().collect()
    }

    /// `Tab` ([`Self::on_tab`]) or `Search` (task 045: kept to its first [`SEARCH_MAX`]
    /// characters, no effect); any other message does nothing.
    fn on_tab_or_search(&mut self, msg: SettingsMsg) -> Vec<SettingsEffect> {
        match msg {
            SettingsMsg::Tab(tab) => self.on_tab(tab),
            SettingsMsg::Search(q) => {
                self.search = q.chars().take(SEARCH_MAX).collect();
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// A tab was selected: the History tab's load (task 027) and, for `General`, the login
    /// item's re-read (task 021.01).
    fn on_tab(&mut self, tab: SettingsTab) -> Vec<SettingsEffect> {
        let mut fx = self.on_history(SettingsMsg::Tab(tab));
        if tab == SettingsTab::General {
            fx.extend(login_effect(self.login.on_show()));
        }
        fx
    }

    /// The Default Profile messages (task 022); every other message → no effect.
    fn on_defaults(&mut self, msg: SettingsMsg) -> Vec<SettingsEffect> {
        match msg {
            SettingsMsg::MakeDefault => {
                let selected = self.selected_id().filter(|_| self.editable());
                app_effect(self.defaults.on_make_default(selected, &self.profiles))
            }
            SettingsMsg::SetConnectOnLaunch(on) => {
                app_effect(self.defaults.on_set(on, &self.profiles))
            }
            SettingsMsg::App(snapshot) => {
                self.hotkey.on_snapshot((*snapshot).clone());
                self.trusted.on_snapshot((*snapshot).clone());
                self.dock.on_snapshot((*snapshot).clone());
                self.defaults.on_snapshot(*snapshot);
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn on_import(&mut self, msg: ImportMsg) -> Vec<SettingsEffect> {
        let Some(sheet) = self.import.as_mut() else {
            return Vec::new();
        };
        match sheet.update(msg, &self.profiles, self.busy) {
            SheetOut::Nothing => Vec::new(),
            SheetOut::ChooseFile => vec![SettingsEffect::ChooseFile],
            SheetOut::Read { seq, source } => {
                vec![SettingsEffect::Run(Box::new(Job::ReadImport {
                    seq,
                    source,
                }))]
            }
            SheetOut::Import(inputs) => {
                self.busy = true;
                vec![SettingsEffect::Run(Box::new(Job::Import { inputs }))]
            }
            SheetOut::Close => {
                if let Some(mut s) = self.import.take() {
                    s.clear();
                }
                Vec::new()
            }
        }
    }

    /// The Agent quits: nothing is asked and nothing is saved (the caller drops the state).
    #[must_use]
    pub fn on_agent_quit(&mut self) -> Vec<SettingsEffect> {
        self.prompt = None;
        if let Some(mut s) = self.import.take() {
            s.clear();
        }
        self.form.clear_password();
        self.form.clear_totp();
        Vec::new()
    }

    fn on_select(&mut self, id: ProfileId) -> Vec<SettingsEffect> {
        if self.selected == Some(Selected::Existing(id)) || self.profile(id).is_none() {
            return Vec::new();
        }
        if self.is_dirty() {
            self.prompt = Some(Prompt::Unsaved {
                then: After::Select(id),
                can_save: self.can_save(),
            });
            return Vec::new();
        }
        self.select(id)
    }

    fn on_add(&mut self) -> Vec<SettingsEffect> {
        if self.profiles.len() >= MAX_PROFILES {
            return Vec::new();
        }
        if self.is_dirty() {
            self.prompt = Some(Prompt::Unsaved {
                then: After::Add,
                can_save: true,
            });
            return Vec::new();
        }
        self.add();
        Vec::new()
    }

    fn on_duplicate(&mut self) -> Vec<SettingsEffect> {
        if self.selected_id().is_none() || self.profiles.len() >= MAX_PROFILES {
            return Vec::new();
        }
        if self.is_dirty() {
            self.prompt = Some(Prompt::Unsaved {
                then: After::Duplicate,
                can_save: self.can_save(),
            });
            return Vec::new();
        }
        self.duplicate()
    }

    /// Duplicates the selected saved Profile (the copy is selected when the result comes).
    fn duplicate(&mut self) -> Vec<SettingsEffect> {
        match self.selected_id() {
            Some(id) if self.profiles.len() < MAX_PROFILES => {
                self.busy = true;
                self.banner = None;
                vec![SettingsEffect::Run(Box::new(Job::Duplicate(id)))]
            }
            _ => Vec::new(),
        }
    }

    /// Selects saved Profile `id` and asks for its password status (the form waits, busy).
    fn select(&mut self, id: ProfileId) -> Vec<SettingsEffect> {
        let Some(p) = self.profile(id) else {
            return Vec::new();
        };
        let fields = Fields::of(p);
        let username = p.fields().username().clone();
        self.selected = Some(Selected::Existing(id));
        self.baseline = fields.clone();
        self.form = FormBuffers {
            fields,
            remember: false,
            password: PasswordBuffer::new(),
            totp: PasswordBuffer::new(),
            change_password: false,
            change_totp: false,
        };
        self.baseline_remember = false;
        self.status = PasswordStatus::Unknown;
        self.totp_status = TotpStatus::Unknown;
        self.errors.clear();
        if self.read_only.is_some() {
            return Vec::new();
        }
        self.busy = true;
        vec![SettingsEffect::Run(Box::new(Job::Status { id, username }))]
    }

    fn add(&mut self) {
        let fields = Fields::new_profile(new_profile_name(&self.profiles));
        self.selected = Some(Selected::New);
        self.baseline = fields.clone();
        self.form = FormBuffers {
            fields,
            remember: false,
            password: PasswordBuffer::new(),
            totp: PasswordBuffer::new(),
            change_password: false,
            change_totp: false,
        };
        self.baseline_remember = false;
        self.status = PasswordStatus::NotStored;
        self.totp_status = TotpStatus::NotStored;
        self.errors.clear();
        self.banner = None;
    }

    fn deselect(&mut self) {
        self.selected = None;
        self.form = FormBuffers::default();
        self.baseline = Fields::default();
        self.baseline_remember = false;
        self.status = PasswordStatus::NotStored;
        self.totp_status = TotpStatus::NotStored;
        self.errors.clear();
    }

    fn revert(&mut self) {
        self.form.fields = self.baseline.clone();
        self.form.remember = self.baseline_remember;
        self.form.clear_password();
        self.form.clear_totp();
        self.errors.clear();
    }

    /// Sets the status and the `Remember password` toggle from it (the plan's status → form table).
    fn set_status(&mut self, status: PasswordStatus) {
        self.status = status;
        self.baseline_remember = status == PasswordStatus::Stored;
        self.form.remember = self.baseline_remember;
    }

    fn save(&mut self, after: Option<After>) -> Vec<SettingsEffect> {
        let valid = match validate(&self.form) {
            Ok(v) => v,
            Err(errors) => {
                self.errors = errors;
                self.after_save = None;
                return Vec::new();
            }
        };
        let (target, old) = match self.selected {
            Some(Selected::Existing(id)) => (
                SaveTarget::Existing(id),
                self.profile(id).map(|p| p.fields().username().clone()),
            ),
            Some(Selected::New) => (SaveTarget::New, None),
            None => return Vec::new(),
        };
        let keychain = match self.form.fields.auth {
            Auth::Password => keychain_plan(
                PlanInput {
                    old: old.as_ref(),
                    new: &self.form.fields.username,
                    remember: self.form.remember,
                    baseline_remember: self.baseline_remember,
                    status: self.status,
                },
                valid.password,
            ),
            Auth::Sso => {
                let saved = match self.selected {
                    Some(Selected::Existing(id)) => self.profile(id).map(|p| p.fields().auth()),
                    _ => None,
                };
                sso_keychain_plan(old.as_ref(), saved)
            }
        };
        self.errors.clear();
        self.banner = None;
        self.busy = true;
        self.after_save = after;
        // The fingerprint is read-only and changes only through `Clear`, so a form without one
        // over a baseline with one means `Clear` was pressed since the form was loaded.
        let fingerprint =
            if self.form.fields.fingerprint.is_none() && self.baseline.fingerprint.is_some() {
                FingerprintPlan::Clear
            } else {
                FingerprintPlan::Keep
            };
        vec![SettingsEffect::Run(Box::new(Job::Save {
            target,
            input: valid.input,
            keychain,
            fingerprint,
            totp: valid.totp,
        }))]
    }

    fn then(&mut self, after: After) -> Vec<SettingsEffect> {
        match after {
            After::Close => vec![SettingsEffect::CloseWindow],
            After::Select(id) => self.select(id),
            After::Add => {
                self.add();
                Vec::new()
            }
            After::Duplicate => self.duplicate(),
        }
    }

    fn on_answer(&mut self, choice: PromptChoice) -> Vec<SettingsEffect> {
        let Some(prompt) = self.prompt.take() else {
            return Vec::new();
        };
        match (prompt, choice) {
            (_, PromptChoice::Cancel) => Vec::new(),
            (
                Prompt::Unsaved {
                    then,
                    can_save: true,
                },
                PromptChoice::Save,
            ) => self.save(Some(then)),
            (Prompt::Unsaved { then, .. }, PromptChoice::Discard) => {
                self.revert();
                self.then(then)
            }
            (Prompt::ConfirmDelete(id), PromptChoice::Confirm) if self.active != Some(id) => {
                self.busy = true;
                self.banner = None;
                vec![SettingsEffect::Run(Box::new(Job::Delete(id)))]
            }
            (Prompt::ConfirmForget(id), PromptChoice::Confirm) => {
                self.busy = true;
                self.banner = None;
                vec![SettingsEffect::Run(Box::new(Job::Forget(id)))]
            }
            (Prompt::ConfirmRemoveTotp(id), PromptChoice::Confirm) => {
                self.busy = true;
                self.banner = None;
                vec![SettingsEffect::Run(Box::new(Job::RemoveTotp(id)))]
            }
            // A choice the prompt doesn't offer (or Delete of a Profile that became active):
            // the prompt stays open.
            (p, _) => {
                self.prompt = Some(p);
                Vec::new()
            }
        }
    }

    fn on_result(&mut self, r: JobResult) -> Vec<SettingsEffect> {
        if let Outcome::ImportRead { seq, result } = r.outcome {
            // A read is not a write: `busy` and the selection stay as they are.
            self.set_list(r.list);
            if let Some(sheet) = self.import.as_mut() {
                sheet.on_read(seq, result, &self.profiles);
            }
            return Vec::new();
        }
        // A `Pin` job is the trust flow's (task 013), never the window's: it leaves `busy`.
        if !matches!(
            r.outcome,
            Outcome::Pinned { .. } | Outcome::PinRefused { .. }
        ) {
            self.busy = false;
        }
        self.set_list(r.list);
        if r.read_only.is_none() && self.read_only.is_some() {
            self.banner = None;
        }
        self.read_only = r.read_only;
        if let Some(cause) = &self.read_only {
            self.banner = Some(text::read_only_banner(cause));
        }
        let mut effects = Vec::new();
        match r.outcome {
            Outcome::Loaded => {
                let keep = self.selected_id().filter(|id| self.profile(*id).is_some());
                match (keep, self.profiles.first().map(Profile::id)) {
                    (Some(id), _) => {
                        self.selected = None;
                        effects = self.select(id);
                    }
                    (None, Some(first)) => effects = self.select(first),
                    (None, None) => self.deselect(),
                }
            }
            Outcome::Status { id, status, totp } => {
                if self.selected_id() == Some(id) {
                    self.set_status(status);
                    self.totp_status = totp;
                }
            }
            Outcome::Saved {
                id,
                status,
                keychain,
                totp,
            } => effects = self.on_saved(id, status, keychain, totp),
            Outcome::SaveRefused(e) => self.on_save_refused(&e),
            Outcome::Pinned { id, pin } => self.on_pinned(id, &pin),
            Outcome::Duplicated(id) => {
                let fx = self.select(id);
                effects = self.after_kept(id, fx);
            }
            Outcome::DuplicateRefused(e) | Outcome::DeleteRefused(e) => {
                if self.read_only.is_none() {
                    self.banner =
                        text::store_banner(&e).map(|t| t.replacen("Not saved", "Not changed", 1));
                }
            }
            Outcome::Deleted { id, keychain } => {
                if self.selected_id() == Some(id) {
                    self.deselect();
                }
                if let Err(e) = keychain {
                    self.banner = Some(format!(
                        "Profile deleted; its Keychain items could not be removed: {}",
                        text::keychain_error_text(e)
                    ));
                }
            }
            Outcome::ImportRead { .. } | Outcome::PinRefused { .. } => {}
            Outcome::Imported(ids) => {
                if let Some(mut s) = self.import.take() {
                    s.clear();
                }
                self.banner = Some(text::imported_banner(ids.len()));
            }
            Outcome::ImportRefused(e) => match self.import.as_mut() {
                Some(sheet) => sheet.on_refused(text::import_refused_text(&e)),
                None => self.banner = Some(text::import_refused_text(&e)),
            },
            Outcome::TotpRemoved { id, result, totp } => self.on_totp_removed(id, result, totp),
            Outcome::Forgot {
                id,
                result,
                status,
                totp,
            } => self.on_forgot(id, result, status, totp),
        }
        if self
            .selected_id()
            .is_some_and(|id| self.profile(id).is_none())
        {
            self.deselect();
        }
        effects
    }

    /// A `RemoveTotp` result (task 019).
    fn on_totp_removed(
        &mut self,
        id: ProfileId,
        result: Result<(), CredentialError>,
        totp: TotpStatus,
    ) {
        if self.selected_id() == Some(id) {
            self.totp_status = totp;
        }
        if let Err(e) = result {
            self.banner = Some(format!(
                "TOTP secret not removed: {}",
                text::keychain_error_text(e)
            ));
        }
    }

    /// A `Forget` result.
    fn on_forgot(
        &mut self,
        id: ProfileId,
        result: Result<(), CredentialError>,
        status: PasswordStatus,
        totp: TotpStatus,
    ) {
        if self.selected_id() == Some(id) {
            self.totp_status = totp;
            self.status = status;
            self.baseline_remember = status == PasswordStatus::Stored;
            if !self.baseline_remember {
                self.form.remember = false;
                self.form.clear_password();
            }
        }
        if let Err(e) = result {
            self.banner = Some(format!(
                "Password not forgotten: {}",
                text::keychain_error_text(e)
            ));
        }
    }

    /// A pin stored by the trust flow (task 013): the read-only field shows it and a later Save
    /// keeps it; the dirty flag is unchanged (form and baseline move together).
    fn on_pinned(&mut self, id: ProfileId, pin: &Fingerprint) {
        if self.selected_id() == Some(id) {
            let shown = Some(pin.as_str().to_owned());
            self.form.fields.fingerprint.clone_from(&shown);
            self.baseline.fingerprint = shown;
        }
    }

    fn on_saved(
        &mut self,
        id: ProfileId,
        status: PasswordStatus,
        keychain: KeychainOutcome,
        totp: TotpSave,
    ) -> Vec<SettingsEffect> {
        self.selected = None;
        let _ = self.select(id);
        self.busy = false;
        self.set_status(status);
        self.totp_status = totp.status;
        if let Some(banner) = saved_banner(keychain, totp.failed) {
            self.banner = Some(banner);
        }
        let effects = self
            .after_save
            .take()
            .map_or_else(Vec::new, |after| self.then(after));
        self.after_kept(id, effects)
    }

    /// After a Profile `id` was saved or duplicated (task 046), unless `effects` close the
    /// window: the Profiles tab is shown, `id` is revealed in the list while it is still the
    /// selection, and `FocusWindow` comes first.
    fn after_kept(
        &mut self,
        id: ProfileId,
        mut effects: Vec<SettingsEffect>,
    ) -> Vec<SettingsEffect> {
        if effects
            .iter()
            .any(|e| matches!(e, SettingsEffect::CloseWindow))
        {
            return effects;
        }
        let _ = self.history.on_tab(SettingsTab::Profiles);
        if self.selected_id() == Some(id) {
            let n = self.reveal.map_or(1, |(_, n)| n.wrapping_add(1));
            self.reveal = Some((id, n));
        }
        effects.insert(0, SettingsEffect::FocusWindow);
        effects
    }

    fn on_save_refused(&mut self, e: &StoreError) {
        self.after_save = None;
        self.form.clear_password();
        self.form.clear_totp();
        if let StoreError::Invalid(fe) = e {
            match FormField::of(fe.field) {
                Some(f) => self.errors = vec![(f, text::field_text(f, fe.reason))],
                None => self.banner = Some(format!("Not saved: {e}")),
            }
        } else if self.read_only.is_none() {
            self.banner = text::store_banner(e);
        }
    }

    /// The list rows, sorted like the menu.
    fn rows(&self, existing: Option<ProfileId>) -> Vec<Row> {
        let default = self.defaults.default_of(&self.profiles);
        self.profiles
            .iter()
            .map(|p| Row {
                id: p.id(),
                name: p.fields().name().as_str().to_owned(),
                active: self.active == Some(p.id()),
                selected: existing == Some(p.id()),
                default: default == Some(p.id()),
                server: p.fields().server_url().as_str().to_owned(),
            })
            .filter(|r| row_matches(r, &self.search))
            .collect()
    }

    /// The open prompt as drawn.
    fn prompt_view(&self, p: Prompt) -> PromptView {
        let name = |id: ProfileId| {
            self.profile(id)
                .map_or_else(String::new, |p| p.fields().name().as_str().to_owned())
        };
        match p {
            Prompt::Unsaved { can_save, .. } => {
                let shown = if self.form.fields.name.is_empty() {
                    "this Profile".to_owned()
                } else {
                    format!("\"{}\"", self.form.fields.name)
                };
                let mut buttons = Vec::new();
                if can_save {
                    buttons.push((PromptChoice::Save, "Save"));
                }
                buttons.extend([
                    (PromptChoice::Discard, "Discard"),
                    (PromptChoice::Cancel, "Cancel"),
                ]);
                PromptView {
                    text: format!("Save changes to {shown}?"),
                    buttons,
                    default: if can_save {
                        PromptChoice::Save
                    } else {
                        PromptChoice::Cancel
                    },
                }
            }
            Prompt::ConfirmDelete(id) => PromptView {
                text: format!(
                    "Delete \"{}\"? Its saved password and TOTP secret are removed too.",
                    name(id)
                ),
                buttons: vec![
                    (PromptChoice::Confirm, "Delete"),
                    (PromptChoice::Cancel, "Cancel"),
                ],
                default: PromptChoice::Confirm,
            },
            Prompt::ConfirmForget(id) => PromptView {
                text: format!(
                    "Forget the saved password for \"{}\"? Its saved session and TOTP secret are removed too.",
                    name(id)
                ),
                buttons: vec![
                    (PromptChoice::Confirm, "Forget"),
                    (PromptChoice::Cancel, "Cancel"),
                ],
                default: PromptChoice::Confirm,
            },
            Prompt::ConfirmRemoveTotp(id) => PromptView {
                text: format!("Remove the saved TOTP secret for \"{}\"?", name(id)),
                buttons: vec![
                    (PromptChoice::Confirm, "Remove"),
                    (PromptChoice::Cancel, "Cancel"),
                ],
                default: PromptChoice::Confirm,
            },
        }
    }

    /// What the window draws.
    #[must_use]
    pub fn view(&self) -> SettingsView {
        let editable = self.editable();
        let fields = self.fields_enabled();
        let existing = self.selected_id();
        let at_cap = self.profiles.len() >= MAX_PROFILES;
        let rows = self.rows(existing);
        let prompt = self.prompt.map(|p| self.prompt_view(p));
        let dirty = self.is_dirty();
        let delete_active = existing.is_some() && existing == self.active;
        SettingsView {
            rows,
            selected: self.selected,
            list: !self.busy && self.prompt.is_none() && self.import.is_none(),
            add: editable && !at_cap,
            duplicate: editable && existing.is_some() && !at_cap,
            delete: editable && existing.is_some() && !delete_active,
            fields,
            auth: self.auth_view(),
            password_rows: self.form.fields.auth == Auth::Password,
            remember: self.password_rows(),
            password: self.password_enabled(),
            forget: self.forget_enabled(),
            clear_fingerprint: fields && self.form.fields.fingerprint.is_some(),
            save: fields && dirty,
            revert: fields && dirty,
            add_tooltip: at_cap.then_some(text::AT_CAP),
            duplicate_tooltip: at_cap.then_some(text::AT_CAP),
            delete_tooltip: delete_active.then_some(text::DISCONNECT_FIRST),
            errors: self.errors.clone(),
            banner: self.banner.clone(),
            note: (existing.is_some() && existing == self.active).then_some(text::ACTIVE_NOTE),
            prompt,
            password_row: Self::secret_row(
                self.status == PasswordStatus::Stored,
                self.form.change_password,
            ),
            change_password: self.can_change(SecretKind::Password),
            totp: self.password_rows(),
            remove_totp: self.remove_totp_enabled(),
            totp_row: Self::secret_row(
                self.totp_status == TotpStatus::Stored,
                self.form.change_totp,
            ),
            change_totp: self.can_change(SecretKind::Totp),
            header: self.selected.map(|_| HeaderView {
                name: self.form.fields.name.clone(),
                server: self.form.fields.server.clone(),
                protocol: self.form.fields.protocol,
            }),
            empty: self.profiles.is_empty() && self.selected.is_none(),
            import: editable && !at_cap,
            import_tooltip: at_cap.then_some(text::IMPORT_AT_CAP),
            sheet: self
                .import
                .as_ref()
                .map(|s| s.view(&self.profiles, self.busy)),
            general: self.login.view(),
            make_default: editable && self.defaults.can_make_default(existing, &self.profiles),
            launch: self.defaults.view(&self.profiles),
            dock: self.dock.view(),
            reveal: self.reveal,
            trusted: self.trusted.view(),
            hotkey: self.hotkey.view(),
            routing_mode: self.form.fields.routing_mode,
            add_include: self.add_network_enabled(RouteList::Include),
            add_extra: self.add_network_enabled(RouteList::Extra),
            dns_mode: self.form.fields.dns_mode,
            add_dns_server: self.add_dns_enabled(DnsList::Servers),
            add_search_domain: self.add_dns_enabled(DnsList::SearchDomains),
            kill_switch: self.form.fields.kill_switch,
            allow_lan: self.form.fields.allow_lan,
            kill_switch_enabled: self.fields_enabled(),
            allow_lan_enabled: self.fields_enabled() && self.form.fields.kill_switch,
            history: self.history.view(&self.profiles),
            cli_command: self.cli_command.clone(),
            search: self.search.clone(),
            total: self.profiles.len(),
            reconnect_timeout: existing
                .and_then(|id| self.profile(id))
                .and_then(|p| p.fields().options().reconnect_timeout_secs)
                .map(crate::profile::ReconnectTimeout::secs),
        }
    }

    /// Sets the `Command-line tool` row's command (task 036; `control::install::ln_command` of
    /// the Agent's executable).
    pub fn set_cli_command(&mut self, command: Option<String>) {
        self.cli_command = command;
    }
}

/// The effect of an app-settings job, if any.
fn app_effect(job: Option<AppJob>) -> Vec<SettingsEffect> {
    job.map(SettingsEffect::App).into_iter().collect()
}

/// The effect of a login-item request, if any.
fn login_effect(req: Option<LoginItemRequest>) -> Vec<SettingsEffect> {
    req.map(SettingsEffect::LoginItem).into_iter().collect()
}

/// The banner after a Save: the failed Keychain step's banner, the TOTP step's, both joined with
/// `; `, or none.
fn saved_banner(keychain: KeychainOutcome, totp: Option<CredentialError>) -> Option<String> {
    let password = match keychain {
        KeychainOutcome::Failed { op, error } => Some(keychain_banner(op, error)),
        KeychainOutcome::Done => None,
    };
    let totp = totp.map(|e| format!("TOTP secret not saved: {}", text::keychain_error_text(e)));
    match (password, totp) {
        (Some(p), Some(t)) => Some(format!("{p}; {t}")),
        (p, t) => p.or(t),
    }
}

/// The banner of a failed Keychain step of a Save (closed table).
#[must_use]
pub fn keychain_banner(op: KeychainOp, error: CredentialError) -> String {
    let what = match op {
        KeychainOp::Set => "Password not saved",
        KeychainOp::Remove => "Password not removed",
        KeychainOp::Move => "Password not moved",
        KeychainOp::RemoveOld => {
            return "The old saved password could not be removed; it is retried on the next Save"
                .to_owned();
        }
        KeychainOp::RemoveCookie => "Saved session not removed",
        KeychainOp::RemoveTotp => "TOTP secret not removed",
    };
    format!("{what}: {}", text::keychain_error_text(error))
}
