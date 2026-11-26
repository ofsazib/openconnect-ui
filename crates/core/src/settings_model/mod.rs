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
//! | busy | `Worker`, `Active`, `CloseRequested`, `Answer(Cancel)`, `Answer(Discard)`, `SetOpenAtLogin(_)`, `OpenLoginItems`, `LoginItemDone(_)`, `SetConnectOnLaunch(_)`, `App(_)` | ignored |
//! | read-only | `Select`, `CloseRequested`, `Answer(Cancel)`, `Answer(Discard)`, `Worker`, `Active`, `SetOpenAtLogin(_)`, `OpenLoginItems`, `LoginItemDone(_)`, `Import(Cancel)`, `SetConnectOnLaunch(_)`, `App(_)` | ignored |
//! | a prompt is open | `Answer(_)`, `Worker`, `Active`, `LoginItemDone(_)`, `App(_)` | ignored |
//! | the import sheet is open | `Import(_)`, `Worker`, `Active`, `LoginItemDone(_)`, `App(_)` | ignored |
//!
//! When more than one state holds, a message must pass every one of them (the intersection).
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
//! on Revert, on a Profile switch and with the state on close.
//!
//! The General section (Open at login, task 021) is a [`LoginItemModel`]: it sends a login-item
//! call only for a known, toggleable status with nothing in flight, keeps at most one queued
//! intent, and applies only results that carry its own `WindowEpoch` and in-flight job.
//!
//! The Default Profile controls (task 022) are a [`DefaultSection`]: `MakeDefault` and
//! `SetConnectOnLaunch` become [`SettingsEffect::App`] jobs only while `settings.toml` is
//! writable and no app job is in flight; `App` carries the worker's [`AppSnapshot`].
//! `MakeDefault` also needs the editor to be editable with a saved Profile selected that is not
//! already the Default Profile.

pub mod form;
pub mod general;
pub mod import;
pub mod launch;
pub mod password_buffer;
pub mod text;

#[cfg(test)]
mod default_tests;
#[cfg(test)]
mod import_tests;
#[cfg(test)]
mod login_tests;
#[cfg(test)]
mod tests;

use std::fmt;

use crate::credentials::CredentialError;
use crate::import::{ImportError, ImportReport, ImportSource};
use crate::login_item::{LoginItemRequest, LoginItemResult};
use crate::profile::{
    LoadError, MAX_PROFILES, Profile, ProfileId, ProfileInput, StoreError, Username,
};

pub use form::{
    FormBuffers, FormEdit, FormField, KeychainPlan, PlanInput, PlanKind, Secret, Text, ValidForm,
    keychain_plan, validate,
};
pub use general::{GeneralView, LoginItemModel};
pub use launch::{AppJob, AppJobError, AppSeq, AppSnapshot, DefaultSection, LaunchView};
pub use import::{
    ImportEdit, ImportMsg, ImportRow, ImportSheet, ImportView, NotImportedRow, SheetStatus,
};
pub use password_buffer::PasswordBuffer;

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

/// Work for the store and Keychain worker (closed list). `Debug` prints no secret (the
/// password's own `Debug` is redacted; usernames and the input redact themselves).
#[derive(Debug)]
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
    },
    /// Duplicate a Profile (no credential call).
    Duplicate(ProfileId),
    /// Delete a Profile and every Keychain item of its id.
    Delete(ProfileId),
    /// Delete every Keychain item of a Profile's id (its passwords and Session cookie).
    Forget(ProfileId),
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
    },
    /// The Profile was saved.
    Saved {
        /// Its id (new for an add).
        id: ProfileId,
        /// What is stored after the Keychain plan.
        status: PasswordStatus,
        /// How the Keychain plan ended.
        keychain: KeychainOutcome,
    },
    /// The store refused the Save; no Keychain call ran.
    SaveRefused(StoreError),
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
    /// The fingerprint's `Clear`.
    ClearFingerprint,
    /// `Remember password` changed.
    SetRemember(bool),
    /// The protocol drop-down changed.
    SetProtocol(crate::profile::Protocol),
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
    /// `Make Default` for the selected Profile (task 022).
    MakeDefault,
    /// The Connect on launch checkbox was set (task 022).
    SetConnectOnLaunch(bool),
    /// The Settings worker reported the app settings (task 022).
    App(Box<AppSnapshot>),
}

/// What the caller does after a message (closed list).
#[derive(Debug)]
pub enum SettingsEffect {
    /// Send this job to the worker.
    Run(Box<Job>),
    /// Close the window (drop the state).
    CloseWindow,
    /// Show the import file picker on the main thread; its answer comes back as
    /// `Import(FileChosen(_))`.
    ChooseFile,
    /// Send this request to the login-item worker (task 021).
    LoginItem(LoginItemRequest),
    /// Send this app-settings job to the Settings worker (task 022).
    App(AppJob),
}

/// The selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selected {
    /// A saved Profile.
    Existing(ProfileId),
    /// The unsaved new Profile.
    New,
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
    /// The password field's placeholder.
    pub password_hint: Option<&'static str>,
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
    errors: Vec<(FormField, &'static str)>,
    banner: Option<String>,
    prompt: Option<Prompt>,
    busy: bool,
    after_save: Option<After>,
    import: Option<ImportSheet>,
    login: LoginItemModel,
    defaults: DefaultSection,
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
        | SettingsMsg::SetConnectOnLaunch(_)
        | SettingsMsg::App(_) => true,
        SettingsMsg::OpenImport
        | SettingsMsg::MakeDefault
        | SettingsMsg::Import(_)
        | SettingsMsg::Select(_)
        | SettingsMsg::Add
        | SettingsMsg::Duplicate
        | SettingsMsg::DeleteClicked
        | SettingsMsg::ForgetClicked
        | SettingsMsg::ClearFingerprint
        | SettingsMsg::SetRemember(_)
        | SettingsMsg::SetProtocol(_)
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
        | SettingsMsg::SetConnectOnLaunch(_)
        | SettingsMsg::App(_) => true,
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
        | SettingsMsg::ClearFingerprint
        | SettingsMsg::SetRemember(_)
        | SettingsMsg::SetProtocol(_)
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
        | SettingsMsg::App(_) => true,
        SettingsMsg::OpenImport
        | SettingsMsg::MakeDefault
        | SettingsMsg::SetConnectOnLaunch(_)
        | SettingsMsg::Import(_)
        | SettingsMsg::Select(_)
        | SettingsMsg::Add
        | SettingsMsg::Duplicate
        | SettingsMsg::DeleteClicked
        | SettingsMsg::ForgetClicked
        | SettingsMsg::ClearFingerprint
        | SettingsMsg::SetRemember(_)
        | SettingsMsg::SetProtocol(_)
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
        | SettingsMsg::App(_) => true,
        SettingsMsg::OpenImport
        | SettingsMsg::MakeDefault
        | SettingsMsg::SetConnectOnLaunch(_)
        | SettingsMsg::SetOpenAtLogin(_)
        | SettingsMsg::OpenLoginItems
        | SettingsMsg::Select(_)
        | SettingsMsg::Add
        | SettingsMsg::Duplicate
        | SettingsMsg::DeleteClicked
        | SettingsMsg::ForgetClicked
        | SettingsMsg::ClearFingerprint
        | SettingsMsg::SetRemember(_)
        | SettingsMsg::SetProtocol(_)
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
            errors: Vec::new(),
            banner: None,
            prompt: None,
            busy: true,
            after_save: None,
            import: None,
            login,
            defaults: DefaultSection::default(),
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
                || !self.form.password.is_empty())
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
    /// `password` flag is on (the same two functions decide both); the import sheet's buffers
    /// (while it is open) only while no job runs.
    pub fn edit(&mut self) -> FormEdit<'_> {
        let fields = self.fields_enabled();
        let password = self.password_enabled();
        let controls = !self.busy;
        let mut edit = FormEdit::new(&mut self.form, fields, password);
        edit.import = self.import.as_mut().map(|s| s.edit(controls));
        edit
    }

    fn password_enabled(&self) -> bool {
        self.fields_enabled() && self.form.remember
    }

    /// Applies `msg` (filtered by the module's allow-lists) and returns the effects.
    pub fn update(&mut self, msg: SettingsMsg) -> Vec<SettingsEffect> {
        if (self.busy && !busy_passes(&msg))
            || (self.read_only.is_some() && !read_only_passes(&msg))
            || (self.prompt.is_some() && !prompt_passes(&msg))
            || (self.import.is_some() && !sheet_passes(&msg))
        {
            return Vec::new();
        }
        match msg {
            SettingsMsg::Select(id) => self.on_select(id),
            SettingsMsg::Add => self.on_add(),
            SettingsMsg::Duplicate => self.on_duplicate(),
            SettingsMsg::DeleteClicked => {
                if let Some(id) = self.selected_id()
                    && self.active != Some(id)
                {
                    self.prompt = Some(Prompt::ConfirmDelete(id));
                }
                Vec::new()
            }
            SettingsMsg::ForgetClicked => {
                if let Some(id) = self.selected_id()
                    && self.status != PasswordStatus::NotStored
                {
                    self.prompt = Some(Prompt::ConfirmForget(id));
                }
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
                        self.form.password.clear();
                    }
                }
                Vec::new()
            }
            SettingsMsg::SetProtocol(p) => {
                if self.fields_enabled() {
                    self.form.fields.protocol = p;
                }
                Vec::new()
            }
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
            SettingsMsg::CloseRequested => {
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
            SettingsMsg::Answer(choice) => self.on_answer(choice),
            SettingsMsg::Worker(result) => self.on_result(result),
            SettingsMsg::Active(active) => {
                self.active = active;
                Vec::new()
            }
            SettingsMsg::SetOpenAtLogin(on) => login_effect(self.login.on_set(on)),
            SettingsMsg::OpenLoginItems => login_effect(self.login.on_open_login_items()),
            SettingsMsg::LoginItemDone(r) => login_effect(self.login.on_result(r)),
            SettingsMsg::MakeDefault
            | SettingsMsg::SetConnectOnLaunch(_)
            | SettingsMsg::App(_) => self.on_defaults(msg),
            SettingsMsg::OpenImport => {
                if self.editable() && self.profiles.len() < MAX_PROFILES {
                    self.import = Some(ImportSheet::new());
                    self.banner = None;
                }
                Vec::new()
            }
            SettingsMsg::Import(msg) => self.on_import(msg),
        }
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
        self.form.password.clear();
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
        };
        self.baseline_remember = false;
        self.status = PasswordStatus::Unknown;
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
        };
        self.baseline_remember = false;
        self.status = PasswordStatus::NotStored;
        self.errors.clear();
        self.banner = None;
    }

    fn deselect(&mut self) {
        self.selected = None;
        self.form = FormBuffers::default();
        self.baseline = Fields::default();
        self.baseline_remember = false;
        self.status = PasswordStatus::NotStored;
        self.errors.clear();
    }

    fn revert(&mut self) {
        self.form.fields = self.baseline.clone();
        self.form.remember = self.baseline_remember;
        self.form.password.clear();
        self.errors.clear();
    }

    /// Sets the status and the checkbox from it (the plan's status → form table).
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
        let keychain = keychain_plan(
            PlanInput {
                old: old.as_ref(),
                new: &self.form.fields.username,
                remember: self.form.remember,
                baseline_remember: self.baseline_remember,
                status: self.status,
            },
            valid.password,
        );
        self.errors.clear();
        self.banner = None;
        self.busy = true;
        self.after_save = after;
        vec![SettingsEffect::Run(Box::new(Job::Save {
            target,
            input: valid.input,
            keychain,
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
        self.busy = false;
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
            Outcome::Status { id, status } => {
                if self.selected_id() == Some(id) {
                    self.set_status(status);
                }
            }
            Outcome::Saved {
                id,
                status,
                keychain,
            } => effects = self.on_saved(id, status, keychain),
            Outcome::SaveRefused(e) => self.on_save_refused(&e),
            Outcome::Duplicated(id) => effects = self.select(id),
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
            Outcome::ImportRead { .. } => {}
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
            Outcome::Forgot { id, result, status } => {
                if self.selected_id() == Some(id) {
                    self.status = status;
                    self.baseline_remember = status == PasswordStatus::Stored;
                    if !self.baseline_remember {
                        self.form.remember = false;
                        self.form.password.clear();
                    }
                }
                if let Err(e) = result {
                    self.banner = Some(format!(
                        "Password not forgotten: {}",
                        text::keychain_error_text(e)
                    ));
                }
            }
        }
        if self
            .selected_id()
            .is_some_and(|id| self.profile(id).is_none())
        {
            self.deselect();
        }
        effects
    }

    fn on_saved(
        &mut self,
        id: ProfileId,
        status: PasswordStatus,
        keychain: KeychainOutcome,
    ) -> Vec<SettingsEffect> {
        self.selected = None;
        let _ = self.select(id);
        self.busy = false;
        self.set_status(status);
        if let KeychainOutcome::Failed { op, error } = keychain {
            self.banner = Some(keychain_banner(op, error));
        }
        self.after_save
            .take()
            .map_or_else(Vec::new, |after| self.then(after))
    }

    fn on_save_refused(&mut self, e: &StoreError) {
        self.after_save = None;
        self.form.password.clear();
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
            })
            .collect()
    }

    /// What the window draws.
    #[must_use]
    pub fn view(&self) -> SettingsView {
        let editable = self.editable();
        let fields = self.fields_enabled();
        let existing = self.selected_id();
        let at_cap = self.profiles.len() >= MAX_PROFILES;
        let rows = self.rows(existing);
        let name = |id: ProfileId| {
            self.profile(id)
                .map_or_else(String::new, |p| p.fields().name().as_str().to_owned())
        };
        let prompt = self.prompt.map(|p| match p {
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
                    "Delete \"{}\"? Its saved password is removed too.",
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
                    "Forget the saved password for \"{}\"? Its saved session is removed too.",
                    name(id)
                ),
                buttons: vec![
                    (PromptChoice::Confirm, "Forget"),
                    (PromptChoice::Cancel, "Cancel"),
                ],
                default: PromptChoice::Confirm,
            },
        });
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
            remember: fields,
            password: self.password_enabled(),
            forget: editable && existing.is_some() && self.status != PasswordStatus::NotStored,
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
            password_hint: (self.status == PasswordStatus::Stored).then_some(text::STORED_HINT),
            import: editable && !at_cap,
            import_tooltip: at_cap.then_some(text::IMPORT_AT_CAP),
            sheet: self
                .import
                .as_ref()
                .map(|s| s.view(&self.profiles, self.busy)),
            general: self.login.view(),
            make_default: editable
                && self
                    .defaults
                    .can_make_default(existing, &self.profiles),
            launch: self.defaults.view(&self.profiles),
        }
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
    };
    format!("{what}: {}", text::keychain_error_text(error))
}
