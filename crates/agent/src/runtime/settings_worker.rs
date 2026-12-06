//! The Settings window's worker (task 011): runs every store and Keychain call of the window,
//! and the password prompt's Keychain check and `set` (task 012), on its own thread,
//! [`WORKER_THREAD`], one message at a time and in order. It sends each [`JobResult`] back as
//! [`UiMsg::SettingsDone`], each check's answer as [`UiMsg::PromptProbe`] and each `set`'s
//! outcome as [`UiMsg::PasswordSaved`].
//!
//! [`WorkerCore`] holds the rules (no thread):
//!
//! - `Save`: the retry list first; then 001 `add` / `update` (a refusal → `SaveRefused`, and no
//!   Keychain call); then the [`KeychainPlan`] (closed list): `Keep` → nothing; `Set` →
//!   `set(id, saved username)`; `Remove` → `delete(id, saved username)`; `Move { old, password }`
//!   → the password (the typed one, or `get(id, old)`; `NotFound` there means nothing to move),
//!   `set` under the saved username, `delete(id, old)`, `delete_cookie(id)`; `DropOld { old }` →
//!   `delete(id, old)`, `delete_cookie(id)`; `Forget { old }` (task 020: a Profile switched to
//!   SSO) → `delete(id, old)`, `delete_totp(id)`, the cookie stays. A failed `get` (other than `NotFound`) or `set` of a
//!   move deletes nothing of `old` (it may be the only copy) but still deletes the cookie. Then
//!   `has_password(id, saved username)` for the checkbox. When the form held a TOTP secret
//!   (task 019), `set_totp(id)` after the plan (only after a successful Profile write); then
//!   `has_totp(id)`.
//! - `Save`'s `server_fingerprint` is never the form's: `FingerprintPlan::Keep` writes the pin the
//!   Profile has in the store when the job runs (`None` for a new Profile), `Clear` writes `None`
//!   (task 013).
//! - `Pin` (task 013, the trust flow's job): no retry list; the Profile missing → `Gone`; its
//!   server or stored pin not the one the user saw → `Changed`; else 001 `update` with the new
//!   pin → `Pinned`, or `Store(e)`. A refusal writes nothing.
//! - `Delete`: the retry list; 001 `delete` (a refusal → no Keychain call); then
//!   `delete_all_for_profile(id)` of that id only.
//! - `Forget`: the retry list; `delete_all_for_profile(id)` (it removes the TOTP item too);
//!   `has_password`; `has_totp`.
//! - `RemoveTotp` (task 019): the retry list; `delete_totp(id)` (`NotFound` is done); `has_totp`.
//! - `Duplicate`: 001 `duplicate` only. `Load`: 001 `reload`. `Status`: `has_password`,
//!   `has_totp`.
//! - No job reads a stored TOTP secret: the worker's TOTP calls are `has_totp`, `set_totp`,
//!   `delete_totp` (`RemoveTotp`, `Forget { old }` and its retry) and `delete_all_for_profile`.
//! - The prompt's `StorePassword { id, username, password }`: `set(id, username)` only while
//!   Profile `id` is listed in the repo with that username (else `Skipped`, no Keychain call); a
//!   successful `set` takes `Password(id, username)` off the retry list. The prompt's `Probe`:
//!   `has_password(id, username)`.
//! - `ReadImport` (task 033): reads and parses the import source (`ocui_core::import::files`);
//!   no store write and no Keychain call. `Import`: clash-renames the names against the store's
//!   list (`import_names`), then 001 `add_many` (one save, all or nothing); no Keychain call.
//!
//! App settings (task 022, [`AppCore`]): the worker also owns `settings.toml` through a
//! [`SettingsRepo`]. Its queue carries [`WorkerJob`]s, so app jobs run in order with Profile
//! jobs. An [`AppJob`] sends one [`UiMsg::AppSettingsDone`] answering it: `SetDefault` of a
//! listed Profile and `SetConnectOnLaunch(false)` save; `SetConnectOnLaunch(true)` saves only
//! with a listed Default Profile (else `NoDefault`); `SetDefault` of an unlisted id →
//! `UnknownProfile`; a read-only file → `ReadOnly`; a failed save → `Io`. Task 023: `AddTrusted`
//! saves the stored list plus the name (refused `Duplicate`, or `ListFull` at 50, with nothing
//! written); `RemoveTrusted` saves the list without the name (a name not in the list writes
//! nothing, no error); `SetDisconnectOnTrusted` saves the flag. Task 024: `SetHotkey` saves the
//! toggle shortcut (or removes it). Task 046: `SetShowInDock` saves the flag. The settings an app
//! job saves start from the stored ones with a dangling Default Profile cleared. After each
//! Profile job (its `SettingsDone` first): `Load` re-reads `settings.toml` and reports it;
//! `Saved`, `Duplicated`, `Deleted` and `Imported` with `profiles.toml` writable clear a stored
//! Default Profile that names no listed Profile (no `default_profile`, `connect_on_launch =
//! false`; the trusted networks, `disconnect_on_trusted`, the toggle shortcut and `show_in_dock` are kept) and report it; every other outcome reports nothing. While `settings.toml` is
//! read-only nothing is cleared (the store reads as the defaults and refuses writes).
//!
//! A `NotFound` from a delete means done. A Keychain delete that fails for another reason is
//! kept in the retry list ([`StaleItem`]) and tried again at the start of each later `Save`,
//! `Delete` and `Forget`; the list lives in this process only. The list never deletes a live
//! account's password: a successful `set(id, u)` takes `Password(id, u)` off the list, and a
//! retry takes off without a Keychain call each entry whose item is live (`Password(id, u)`
//! while Profile `id` is saved with username `u`; `AllOf(id)` while Profile `id` is listed;
//! `Totp(id)` while Profile `id` is listed with `Auth::Password`, so a TOTP secret stored after a
//! switch back to Password is never deleted).
//! `Cookie(id)` is always retried (Known limit 13). Log lines carry Profile ids and
//! error kinds, never a name, username, server or password.

use std::io;
use std::sync::Arc;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use ocui_core::credentials::{CredentialError, CredentialStore, Password};
use ocui_core::import::{ImportError, ImportReport, ImportSource, files, import_names};
use ocui_core::password_prompt::{ProbeId, SaveOutcome};
use ocui_core::profile::{
    Auth, Fingerprint, LoadError, Profile, ProfileId, ProfileInput, ProfileStore, ServerUrl,
    StoreError, Username,
};
use ocui_core::settings::{AppSettings, SettingsLoadError, SettingsStore, SettingsStoreError};
use ocui_core::settings_model::{
    AppJob, AppJobError, AppSeq, AppSnapshot, FingerprintPlan, Job, JobResult, KeychainOp,
    KeychainOutcome, KeychainPlan, Outcome, PasswordStatus, PinRefusal, ReadOnlyCause, SaveTarget,
    TotpSave, TotpStatus,
};
use ocui_core::totp::TotpSecret;
use ocui_core::trust::SsidError;

use super::{UiMsg, UiSink};

/// The worker thread's name.
pub const WORKER_THREAD: &str = "settings-worker";

/// The Profile store as the worker uses it (001's calls). Implemented by [`StoreRepo`] and
/// [`UnavailableRepo`]; tests add fakes.
pub trait ProfileRepo: Send {
    /// Re-reads the file.
    ///
    /// # Errors
    /// The load error (the store is then read-only).
    fn reload(&mut self) -> Result<(), LoadError>;
    /// The Profiles in file order (empty while read-only).
    fn list(&self) -> Vec<Profile>;
    /// Why the store is read-only, when it is.
    fn read_only(&self) -> Option<ReadOnlyCause>;
    /// 001 `add`.
    ///
    /// # Errors
    /// 001's refusal.
    fn add(&mut self, input: &ProfileInput) -> Result<ProfileId, StoreError>;
    /// 001 `update`.
    ///
    /// # Errors
    /// 001's refusal.
    fn update(&mut self, id: ProfileId, input: &ProfileInput) -> Result<(), StoreError>;
    /// 001 `delete`.
    ///
    /// # Errors
    /// 001's refusal.
    fn delete(&mut self, id: ProfileId) -> Result<(), StoreError>;
    /// 001 `duplicate`.
    ///
    /// # Errors
    /// 001's refusal.
    fn duplicate(&mut self, id: ProfileId) -> Result<ProfileId, StoreError>;
    /// 001 `add_many` (one save, all or nothing).
    ///
    /// # Errors
    /// 001's refusal.
    fn add_many(&mut self, inputs: &[ProfileInput]) -> Result<Vec<ProfileId>, StoreError>;
}

/// The Agent's [`ProfileStore`]. Each call panics on the main thread in debug builds
/// (`profile store on the main thread`): the store does file I/O.
#[derive(Debug)]
pub struct StoreRepo(pub ProfileStore);

fn off_main() {
    crate::platform::debug_assert_off_main("profile store");
}

impl ProfileRepo for StoreRepo {
    fn reload(&mut self) -> Result<(), LoadError> {
        off_main();
        self.0.reload()
    }
    fn list(&self) -> Vec<Profile> {
        off_main();
        self.0.list().to_vec()
    }
    fn read_only(&self) -> Option<ReadOnlyCause> {
        off_main();
        self.0.load_error().cloned().map(ReadOnlyCause::Load)
    }
    fn add(&mut self, input: &ProfileInput) -> Result<ProfileId, StoreError> {
        off_main();
        self.0.add(input)
    }
    fn update(&mut self, id: ProfileId, input: &ProfileInput) -> Result<(), StoreError> {
        off_main();
        self.0.update(id, input)
    }
    fn delete(&mut self, id: ProfileId) -> Result<(), StoreError> {
        off_main();
        self.0.delete(id)
    }
    fn duplicate(&mut self, id: ProfileId) -> Result<ProfileId, StoreError> {
        off_main();
        self.0.duplicate(id)
    }
    fn add_many(&mut self, inputs: &[ProfileInput]) -> Result<Vec<ProfileId>, StoreError> {
        off_main();
        self.0.add_many(inputs)
    }
}

/// The store when the Profile folder could not be opened at start: no Profiles, read-only, every
/// write refused with `ReadOnly`.
#[derive(Debug, Default)]
pub struct UnavailableRepo;

impl ProfileRepo for UnavailableRepo {
    fn reload(&mut self) -> Result<(), LoadError> {
        Ok(())
    }
    fn list(&self) -> Vec<Profile> {
        Vec::new()
    }
    fn read_only(&self) -> Option<ReadOnlyCause> {
        Some(ReadOnlyCause::Unavailable)
    }
    fn add(&mut self, _: &ProfileInput) -> Result<ProfileId, StoreError> {
        Err(StoreError::ReadOnly)
    }
    fn update(&mut self, _: ProfileId, _: &ProfileInput) -> Result<(), StoreError> {
        Err(StoreError::ReadOnly)
    }
    fn delete(&mut self, _: ProfileId) -> Result<(), StoreError> {
        Err(StoreError::ReadOnly)
    }
    fn duplicate(&mut self, _: ProfileId) -> Result<ProfileId, StoreError> {
        Err(StoreError::ReadOnly)
    }
    fn add_many(&mut self, _: &[ProfileInput]) -> Result<Vec<ProfileId>, StoreError> {
        Err(StoreError::ReadOnly)
    }
}

/// The worker's store from the start-up result: the opened store, or [`UnavailableRepo`] when
/// the Profile folder could not be opened.
#[must_use]
pub fn repo_of(opened: Result<ProfileStore, crate::profiles::OpenError>) -> Box<dyn ProfileRepo> {
    match opened {
        Ok(store) => Box::new(StoreRepo(store)),
        Err(_) => Box::new(UnavailableRepo),
    }
}

/// A Keychain delete that failed and is tried again (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StaleItem {
    /// The password of this Profile and (old) username.
    Password(ProfileId, Username),
    /// The Session cookie of this Profile.
    Cookie(ProfileId),
    /// Every item of this (deleted) Profile.
    AllOf(ProfileId),
    /// The TOTP secret of this Profile, switched to SSO (task 020).
    Totp(ProfileId),
}

/// The error kind tag of a log line (closed list).
const fn kind(e: CredentialError) -> &'static str {
    match e {
        CredentialError::NotFound => "not_found",
        CredentialError::Locked => "locked",
        CredentialError::AccessDenied => "access_denied",
        CredentialError::InvalidInput(_) => "invalid_input",
        CredentialError::InvalidCookie(_) => "invalid_cookie",
        CredentialError::InvalidTotp => "invalid_totp",
        CredentialError::Other(_) => "other",
    }
}

/// `Ok` for done or `NotFound`; the error otherwise.
fn deleted(r: Result<(), CredentialError>) -> Result<(), CredentialError> {
    match r {
        Ok(()) | Err(CredentialError::NotFound) => Ok(()),
        Err(e) => Err(e),
    }
}

/// A `Pin` job (task 013): compare the stored server and pin with what the user saw, then 001
/// `update` with the new pin. Writes nothing on a refusal.
fn pin_job(
    repo: &mut dyn ProfileRepo,
    id: ProfileId,
    server: &ServerUrl,
    expected: Option<&Fingerprint>,
    pin: Fingerprint,
) -> Outcome {
    let current = repo.list().into_iter().find(|p| p.id() == id);
    let why = match current {
        None => Some(PinRefusal::Gone),
        Some(p)
            if p.fields().server_url() != server || p.fields().server_fingerprint() != expected =>
        {
            Some(PinRefusal::Changed)
        }
        Some(p) => {
            let mut input = p.fields().to_input();
            input.server_fingerprint = Some(pin.as_str().to_owned());
            repo.update(id, &input).err().map(PinRefusal::Store)
        }
    };
    match why {
        None => {
            tracing::info!(event = "pin_stored", profile_id = %id);
            Outcome::Pinned { id, pin }
        }
        Some(why) => {
            let kind = match &why {
                PinRefusal::Gone => "gone",
                PinRefusal::Changed => "changed",
                PinRefusal::Store(_) => "store",
            };
            tracing::warn!(event = "pin_refused", profile_id = %id, why = kind);
            Outcome::PinRefused { id, why }
        }
    }
}

fn status_of(r: Result<bool, CredentialError>) -> PasswordStatus {
    match r {
        Ok(true) => PasswordStatus::Stored,
        Ok(false) => PasswordStatus::NotStored,
        Err(_) => PasswordStatus::Unknown,
    }
}

fn totp_status_of(r: Result<bool, CredentialError>) -> TotpStatus {
    match r {
        Ok(true) => TotpStatus::Stored,
        Ok(false) => TotpStatus::NotStored,
        Err(_) => TotpStatus::Unknown,
    }
}

fn keychain_failed(id: ProfileId, op: &'static str, e: CredentialError) {
    tracing::warn!(event = "settings_keychain_failed", profile_id = %id, op, error = kind(e));
}

/// The worker's rules and retry list, without a thread (see the module docs).
#[derive(Debug, Default)]
pub struct WorkerCore {
    stale: Vec<StaleItem>,
}

impl WorkerCore {
    /// An empty retry list.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The Keychain deletes waiting to be retried.
    #[must_use]
    pub fn stale(&self) -> &[StaleItem] {
        &self.stale
    }

    fn remember(&mut self, item: StaleItem) {
        if !self.stale.contains(&item) {
            self.stale.push(item);
        }
    }

    /// Takes the retry entry of the account `(id, username)` off the list: the worker has just
    /// written that account, so its item is live again.
    fn written(&mut self, id: ProfileId, username: &Username) {
        self.stale
            .retain(|item| !matches!(item, StaleItem::Password(i, u) if *i == id && u == username));
    }

    /// Tries each retry-list delete once; `Ok` and `NotFound` take it off the list. An entry
    /// whose item is live in `repo` ([`is_live`]) is taken off the list without a Keychain call.
    fn retry(&mut self, repo: &dyn ProfileRepo, creds: &dyn CredentialStore) {
        let profiles = repo.list();
        self.stale.retain(|item| {
            if is_live(item, &profiles) {
                return false;
            }
            let r = match item {
                StaleItem::Password(id, u) => deleted(creds.delete(*id, u)),
                StaleItem::Cookie(id) => deleted(creds.delete_cookie(*id)),
                StaleItem::AllOf(id) => creds.delete_all_for_profile(*id).map(drop),
                StaleItem::Totp(id) => deleted(creds.delete_totp(*id)),
            };
            r.is_err()
        });
    }

    /// Stores the prompt's `password` for `id` and `username` when Profile `id` is still listed
    /// with that username; `Skipped` (no Keychain call) otherwise.
    pub fn store_password(
        &mut self,
        id: ProfileId,
        username: &Username,
        password: &Password,
        repo: &dyn ProfileRepo,
        creds: &dyn CredentialStore,
    ) -> SaveOutcome {
        if saved_username(repo, id).as_ref() != Some(username) {
            return SaveOutcome::Skipped;
        }
        match creds.set(id, username, password) {
            Ok(()) => {
                self.written(id, username);
                SaveOutcome::Stored
            }
            Err(e) => SaveOutcome::Failed(e),
        }
    }

    /// Runs `job` against `repo` and `creds`.
    pub fn run(
        &mut self,
        job: Job,
        repo: &mut dyn ProfileRepo,
        creds: &dyn CredentialStore,
    ) -> JobResult {
        let outcome = match job {
            Job::Load => {
                let _ = repo.reload();
                Outcome::Loaded
            }
            Job::Status { id, username } => Outcome::Status {
                id,
                status: status_of(creds.has_password(id, &username)),
                totp: totp_status_of(creds.has_totp(id)),
            },
            Job::Save {
                target,
                mut input,
                keychain,
                fingerprint,
                totp,
            } => {
                self.retry(repo, creds);
                input.server_fingerprint = match (fingerprint, target) {
                    (FingerprintPlan::Keep, SaveTarget::Existing(id)) => repo
                        .list()
                        .iter()
                        .find(|p| p.id() == id)
                        .and_then(|p| p.fields().server_fingerprint())
                        .map(|pin| pin.as_str().to_owned()),
                    (FingerprintPlan::Keep, SaveTarget::New) | (FingerprintPlan::Clear, _) => None,
                };
                self.save(target, &input, (keychain, totp), repo, creds)
            }
            Job::Pin {
                id,
                server,
                expected,
                pin,
            } => pin_job(repo, id, &server, expected.as_ref(), pin),
            Job::Duplicate(id) => match repo.duplicate(id) {
                Ok(new) => {
                    tracing::info!(event = "settings_duplicated", profile_id = %id, copy_id = %new);
                    Outcome::Duplicated(new)
                }
                Err(e) => Outcome::DuplicateRefused(e),
            },
            Job::Delete(id) => {
                self.retry(repo, creds);
                match repo.delete(id) {
                    Ok(()) => {
                        tracing::info!(event = "settings_deleted", profile_id = %id);
                        let keychain = creds.delete_all_for_profile(id).map(drop);
                        if let Err(e) = keychain {
                            keychain_failed(id, "delete_all", e);
                            self.remember(StaleItem::AllOf(id));
                        }
                        Outcome::Deleted { id, keychain }
                    }
                    Err(e) => Outcome::DeleteRefused(e),
                }
            }
            Job::Forget(id) => {
                self.retry(repo, creds);
                let result = creds.delete_all_for_profile(id).map(drop);
                match result {
                    Ok(()) => tracing::info!(event = "settings_forgot", profile_id = %id),
                    Err(e) => keychain_failed(id, "forget", e),
                }
                let username = saved_username(repo, id);
                let status = username.map_or(PasswordStatus::NotStored, |u| {
                    status_of(creds.has_password(id, &u))
                });
                let totp = totp_status_of(creds.has_totp(id));
                Outcome::Forgot {
                    id,
                    result,
                    status,
                    totp,
                }
            }
            Job::RemoveTotp(id) => {
                self.retry(repo, creds);
                let result = deleted(creds.delete_totp(id));
                match result {
                    Ok(()) => tracing::info!(event = "settings_totp_removed", profile_id = %id),
                    Err(e) => keychain_failed(id, "delete_totp", e),
                }
                let totp = totp_status_of(creds.has_totp(id));
                Outcome::TotpRemoved { id, result, totp }
            }
            Job::ReadImport { seq, source } => Outcome::ImportRead {
                seq,
                result: read_import(&source),
            },
            Job::Import { inputs } => import(&inputs, repo),
        };
        JobResult {
            list: repo.list(),
            read_only: repo.read_only(),
            outcome,
        }
    }

    fn save(
        &mut self,
        target: SaveTarget,
        input: &ProfileInput,
        (plan, totp): (KeychainPlan, Option<TotpSecret>),
        repo: &mut dyn ProfileRepo,
        creds: &dyn CredentialStore,
    ) -> Outcome {
        let saved = match target {
            SaveTarget::New => repo.add(input),
            SaveTarget::Existing(id) => repo.update(id, input).map(|()| id),
        };
        let id = match saved {
            Ok(id) => id,
            Err(e) => {
                let profile_id = match target {
                    SaveTarget::Existing(id) => Some(id.to_string()),
                    SaveTarget::New => None,
                };
                tracing::warn!(event = "settings_save_refused", profile_id, error = %e);
                return Outcome::SaveRefused(e);
            }
        };
        tracing::info!(event = "settings_saved", profile_id = %id);
        let Some(username) = saved_username(repo, id) else {
            return Outcome::Saved {
                id,
                status: PasswordStatus::Unknown,
                keychain: KeychainOutcome::Done,
                totp: TotpSave {
                    status: TotpStatus::Unknown,
                    failed: None,
                },
            };
        };
        let keychain = self.apply(id, &username, plan, creds);
        let failed = totp.and_then(|secret| {
            let error = creds.set_totp(id, &secret).err()?;
            keychain_failed(id, "set_totp", error);
            Some(error)
        });
        Outcome::Saved {
            id,
            status: status_of(creds.has_password(id, &username)),
            keychain,
            totp: TotpSave {
                status: totp_status_of(creds.has_totp(id)),
                failed,
            },
        }
    }

    fn apply(
        &mut self,
        id: ProfileId,
        username: &Username,
        plan: KeychainPlan,
        creds: &dyn CredentialStore,
    ) -> KeychainOutcome {
        let fail = |op, op_tag, error| {
            keychain_failed(id, op_tag, error);
            KeychainOutcome::Failed { op, error }
        };
        match plan {
            KeychainPlan::Keep => KeychainOutcome::Done,
            KeychainPlan::Set(p) => match creds.set(id, username, &p) {
                Ok(()) => {
                    self.written(id, username);
                    KeychainOutcome::Done
                }
                Err(e) => fail(KeychainOp::Set, "set", e),
            },
            KeychainPlan::Remove => match deleted(creds.delete(id, username)) {
                Ok(()) => KeychainOutcome::Done,
                Err(e) => fail(KeychainOp::Remove, "remove", e),
            },
            KeychainPlan::Move { old, password } => {
                let value: Result<Option<Password>, CredentialError> = match password {
                    Some(p) => Ok(Some(p)),
                    None => match creds.get(id, &old) {
                        Ok(p) => Ok(Some(p)),
                        Err(CredentialError::NotFound) => Ok(None),
                        Err(e) => Err(e),
                    },
                };
                let moved = value.and_then(|v| match v {
                    Some(p) => creds
                        .set(id, username, &p)
                        .map(|()| self.written(id, username)),
                    None => Ok(()),
                });
                let first = match moved {
                    Ok(()) => self.drop_old(id, &old, creds),
                    Err(e) => Some(fail(KeychainOp::Move, "move", e)),
                };
                let cookie = self.drop_cookie(id, creds);
                first.or(cookie).unwrap_or(KeychainOutcome::Done)
            }
            KeychainPlan::DropOld { old } => {
                let first = self.drop_old(id, &old, creds);
                let cookie = self.drop_cookie(id, creds);
                first.or(cookie).unwrap_or(KeychainOutcome::Done)
            }
            KeychainPlan::Forget { old } => {
                let first = self.drop_old(id, &old, creds);
                let totp = self.drop_totp(id, creds);
                first.or(totp).unwrap_or(KeychainOutcome::Done)
            }
        }
    }

    fn drop_old(
        &mut self,
        id: ProfileId,
        old: &Username,
        creds: &dyn CredentialStore,
    ) -> Option<KeychainOutcome> {
        let error = deleted(creds.delete(id, old)).err()?;
        keychain_failed(id, "remove_old", error);
        self.remember(StaleItem::Password(id, old.clone()));
        Some(KeychainOutcome::Failed {
            op: KeychainOp::RemoveOld,
            error,
        })
    }

    fn drop_cookie(
        &mut self,
        id: ProfileId,
        creds: &dyn CredentialStore,
    ) -> Option<KeychainOutcome> {
        let error = deleted(creds.delete_cookie(id)).err()?;
        keychain_failed(id, "remove_cookie", error);
        self.remember(StaleItem::Cookie(id));
        Some(KeychainOutcome::Failed {
            op: KeychainOp::RemoveCookie,
            error,
        })
    }

    /// Deletes the TOTP secret of a Profile switched to SSO (task 020); a failure goes on the
    /// retry list.
    fn drop_totp(&mut self, id: ProfileId, creds: &dyn CredentialStore) -> Option<KeychainOutcome> {
        let error = deleted(creds.delete_totp(id)).err()?;
        keychain_failed(id, "remove_totp", error);
        self.remember(StaleItem::Totp(id));
        Some(KeychainOutcome::Failed {
            op: KeychainOp::RemoveTotp,
            error,
        })
    }
}

/// Reads an import source on this (worker) thread. Panics on the main thread in debug builds
/// (`import read on the main thread`): it reads files.
///
/// # Errors
/// The source's whole-input refusal.
pub fn read_import(source: &ImportSource) -> Result<ImportReport, ImportError> {
    crate::platform::debug_assert_off_main("import read");
    let result = files::read_source(source);
    match &result {
        Ok(r) => tracing::info!(
            event = "import_read",
            source = source.tag(),
            candidates = r.candidates().len(),
            not_imported = r.not_imported().len()
        ),
        Err(e) => tracing::info!(
            event = "import_read",
            source = source.tag(),
            refused = e.tag()
        ),
    }
    result
}

/// Clash-renames `inputs` against the store's list, then adds them in one save.
fn import(inputs: &[ProfileInput], repo: &mut dyn ProfileRepo) -> Outcome {
    let list = repo.list();
    let names: Vec<&str> = inputs.iter().map(|i| i.name.as_str()).collect();
    let renamed: Vec<ProfileInput> = inputs
        .iter()
        .zip(import_names(&list, &names))
        .map(|(input, name)| ProfileInput {
            name: name.map_or_else(|| input.name.clone(), |n| n.as_str().to_owned()),
            ..input.clone()
        })
        .collect();
    match repo.add_many(&renamed) {
        Ok(ids) => {
            let profile_ids: Vec<String> = ids.iter().map(ToString::to_string).collect();
            tracing::info!(event = "import_saved", count = ids.len(), profile_ids = ?profile_ids);
            Outcome::Imported(ids)
        }
        Err(e) => {
            tracing::warn!(event = "import_refused", error = %e);
            Outcome::ImportRefused(e)
        }
    }
}

/// Whether a retry entry's item belongs to a live account of `profiles` (closed table over
/// [`StaleItem`]): `Password(id, u)` when Profile `id` is saved with username `u`; `AllOf(id)`
/// when Profile `id` is still listed; `Totp(id)` when Profile `id` is listed with
/// `Auth::Password` (task 020: the user may have stored a new TOTP secret since); `Cookie(id)`
/// never (the worker can't tell an old Session cookie from one a later connect saved: Known
/// limit 13).
fn is_live(item: &StaleItem, profiles: &[Profile]) -> bool {
    let saved = |id: ProfileId| profiles.iter().find(|p| p.id() == id);
    match item {
        StaleItem::Password(id, u) => saved(*id).is_some_and(|p| p.fields().username() == u),
        StaleItem::AllOf(id) => saved(*id).is_some(),
        StaleItem::Totp(id) => saved(*id).is_some_and(|p| match p.fields().auth() {
            Auth::Password => true,
            Auth::Sso => false,
        }),
        StaleItem::Cookie(_) => false,
    }
}

fn saved_username(repo: &dyn ProfileRepo, id: ProfileId) -> Option<Username> {
    repo.list()
        .into_iter()
        .find(|p| p.id() == id)
        .map(|p| p.fields().username().clone())
}

/// A job on the worker's queue (closed list): Profile, app-settings and password-prompt jobs
/// share one queue, so they run in the order they were sent.
enum WorkerMsg {
    /// A Settings job (boxed: a Save carries the whole Profile input).
    Job(Box<Job>),
    /// An app-settings job (task 022).
    App(AppJob),
    /// The prompt's `set` after `Connected`.
    StorePassword {
        id: ProfileId,
        username: Username,
        password: Password,
    },
    /// The prompt's Keychain check.
    Probe {
        probe: ProbeId,
        id: ProfileId,
        username: Username,
    },
}

/// Logs a `set` outcome: ids and the error kind only.
fn log_saved(id: ProfileId, outcome: SaveOutcome) {
    match outcome {
        SaveOutcome::Failed(e) => {
            tracing::warn!(event = "password_saved", profile_id = %id, outcome = outcome.kind(), error = kind(e));
        }
        SaveOutcome::Stored | SaveOutcome::Skipped => {
            tracing::info!(event = "password_saved", profile_id = %id, outcome = outcome.kind());
        }
    }
}

/// The running worker: a sender and its thread.
#[derive(Debug)]
pub struct SettingsWorker {
    tx: mpsc::Sender<WorkerMsg>,
    thread: JoinHandle<WorkerCore>,
}

impl SettingsWorker {
    /// Starts the worker thread over `repo` and `creds`; each result goes to `sink`. The thread
    /// logs through the caller's `tracing` dispatcher.
    ///
    /// # Errors
    /// When the OS can't start the thread.
    pub fn spawn(
        repo: Box<dyn ProfileRepo>,
        settings: Box<dyn SettingsRepo>,
        creds: Arc<dyn CredentialStore>,
        sink: Arc<dyn UiSink>,
    ) -> io::Result<Self> {
        let (tx, rx) = mpsc::channel::<WorkerMsg>();
        let dispatch = tracing::dispatcher::get_default(Clone::clone);
        let thread = thread::Builder::new()
            .name(WORKER_THREAD.to_owned())
            .spawn(move || {
                tracing::dispatcher::with_default(&dispatch, || {
                    let mut repo = repo;
                    let mut core = WorkerCore::new();
                    let mut app = AppCore::new(settings);
                    for msg in rx {
                        let reply = match msg {
                            WorkerMsg::Job(job) => {
                                let result = core.run(*job, repo.as_mut(), creds.as_ref());
                                let snapshot = app.after_job(&result);
                                let _ = sink.send(UiMsg::SettingsDone(Box::new(result)));
                                match snapshot {
                                    Some(s) => UiMsg::AppSettingsDone(Box::new(s)),
                                    None => continue,
                                }
                            }
                            WorkerMsg::App(job) => {
                                let s = app.run(job, &repo.list());
                                UiMsg::AppSettingsDone(Box::new(s))
                            }
                            WorkerMsg::StorePassword {
                                id,
                                username,
                                password,
                            } => {
                                let outcome = core.store_password(
                                    id,
                                    &username,
                                    &password,
                                    repo.as_ref(),
                                    creds.as_ref(),
                                );
                                drop(password);
                                log_saved(id, outcome);
                                UiMsg::PasswordSaved {
                                    profile_id: id,
                                    outcome,
                                }
                            }
                            WorkerMsg::Probe {
                                probe,
                                id,
                                username,
                            } => UiMsg::PromptProbe {
                                probe,
                                result: creds.has_password(id, &username),
                            },
                        };
                        let _ = sink.send(reply);
                    }
                    core
                })
            })?;
        Ok(Self { tx, thread })
    }

    /// Queues `job` without blocking; `false` when the thread has ended.
    #[must_use]
    pub fn send(&self, job: Job) -> bool {
        self.tx.send(WorkerMsg::Job(Box::new(job))).is_ok()
    }

    /// Queues the app-settings `job` without blocking; `false` when the thread has ended.
    #[must_use]
    pub fn send_app(&self, job: AppJob) -> bool {
        self.tx.send(WorkerMsg::App(job)).is_ok()
    }

    /// Queues the prompt's `set` of `password` for `id` and `username` (task 012) without
    /// blocking; `false` when the thread has ended (the password is then dropped).
    #[must_use]
    pub fn store_password(&self, id: ProfileId, username: Username, password: Password) -> bool {
        self.tx
            .send(WorkerMsg::StorePassword {
                id,
                username,
                password,
            })
            .is_ok()
    }

    /// Queues the prompt's Keychain check `probe` of `id` and `username` without blocking;
    /// `false` when the thread has ended.
    #[must_use]
    pub fn probe(&self, probe: ProbeId, id: ProfileId, username: Username) -> bool {
        self.tx
            .send(WorkerMsg::Probe {
                probe,
                id,
                username,
            })
            .is_ok()
    }

    /// Stops taking jobs, lets the thread run the queued ones and returns its state; `None` when
    /// the thread panicked.
    #[must_use]
    pub fn finish(self) -> Option<WorkerCore> {
        drop(self.tx);
        self.thread.join().ok()
    }
}

/// `settings.toml` as the worker uses it. Implemented by [`SettingsStoreRepo`] and
/// [`UnavailableSettingsRepo`]; tests add fakes.
pub trait SettingsRepo: Send {
    /// Re-reads the file.
    ///
    /// # Errors
    /// The load error (the store is then read-only).
    fn reload(&mut self) -> Result<(), SettingsLoadError>;
    /// The settings (the defaults while read-only).
    fn get(&self) -> AppSettings;
    /// Why the file is read-only, when it is.
    fn read_only(&self) -> Option<SettingsLoadError>;
    /// Saves `settings`.
    ///
    /// # Errors
    /// `ReadOnly` or the failed step's `Io` kind.
    fn save(&mut self, settings: AppSettings) -> Result<(), SettingsStoreError>;
}

/// The Agent's [`SettingsStore`]. Each call panics on the main thread in debug builds
/// (`settings store on the main thread`): the store does file I/O.
#[derive(Debug)]
pub struct SettingsStoreRepo(pub SettingsStore);

fn settings_off_main() {
    crate::platform::debug_assert_off_main("settings store");
}

impl SettingsRepo for SettingsStoreRepo {
    fn reload(&mut self) -> Result<(), SettingsLoadError> {
        settings_off_main();
        self.0.reload()
    }
    fn get(&self) -> AppSettings {
        settings_off_main();
        self.0.get()
    }
    fn read_only(&self) -> Option<SettingsLoadError> {
        settings_off_main();
        self.0.load_error().cloned()
    }
    fn save(&mut self, settings: AppSettings) -> Result<(), SettingsStoreError> {
        settings_off_main();
        self.0.save(settings)
    }
}

/// `settings.toml` when the app's folder could not be opened at start: the defaults, read-only
/// with this I/O error kind, every save refused with `ReadOnly`.
#[derive(Debug)]
pub struct UnavailableSettingsRepo(pub io::ErrorKind);

impl SettingsRepo for UnavailableSettingsRepo {
    fn reload(&mut self) -> Result<(), SettingsLoadError> {
        Err(SettingsLoadError::Io(self.0))
    }
    fn get(&self) -> AppSettings {
        AppSettings::default()
    }
    fn read_only(&self) -> Option<SettingsLoadError> {
        Some(SettingsLoadError::Io(self.0))
    }
    fn save(&mut self, _: AppSettings) -> Result<(), SettingsStoreError> {
        Err(SettingsStoreError::ReadOnly)
    }
}

const fn job_error(e: SettingsStoreError) -> AppJobError {
    match e {
        SettingsStoreError::ReadOnly => AppJobError::ReadOnly,
        SettingsStoreError::Io(kind) => AppJobError::Io(kind),
    }
}

/// The worker's app-settings rules, without a thread (see the module docs).
pub struct AppCore {
    repo: Box<dyn SettingsRepo>,
}

impl std::fmt::Debug for AppCore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AppCore")
    }
}

impl AppCore {
    /// The rules over `repo`.
    #[must_use]
    pub fn new(repo: Box<dyn SettingsRepo>) -> Self {
        Self { repo }
    }

    fn snapshot(&self, answered: Option<AppSeq>, error: Option<AppJobError>) -> AppSnapshot {
        AppSnapshot {
            settings: self.repo.get(),
            read_only: self.repo.read_only(),
            answered,
            error,
        }
    }

    /// The stored settings with a Default Profile that names no listed Profile cleared; the
    /// trust fields are kept (task 023).
    fn sanitized(&self, profiles: &[Profile]) -> AppSettings {
        let stored = self.repo.get();
        if stored.resolved(profiles.iter().map(Profile::id)).is_some() {
            stored
        } else {
            stored.without_default()
        }
    }

    fn save(&mut self, settings: AppSettings) -> Option<AppJobError> {
        let default_profile = settings.default_profile().map(|id| id.to_string());
        let connect_on_launch = settings.connect_on_launch();
        let trusted_count = settings.trusted().len();
        let disconnect_on_trusted = settings.disconnect_on_trusted();
        let hotkey_set = settings.hotkey().is_some();
        match self.repo.save(settings) {
            Ok(()) => {
                tracing::info!(
                    event = "app_settings_saved",
                    default_profile,
                    connect_on_launch,
                    trusted_count,
                    disconnect_on_trusted,
                    hotkey_set
                );
                None
            }
            Err(e) => {
                tracing::warn!(event = "app_settings_save_failed", error = %e);
                Some(job_error(e))
            }
        }
    }

    /// Runs `job` over the listed `profiles`; the snapshot answers it.
    pub fn run(&mut self, job: AppJob, profiles: &[Profile]) -> AppSnapshot {
        let listed = |id: ProfileId| profiles.iter().any(|p| p.id() == id);
        let (seq, error) = match job {
            job if self.repo.read_only().is_some() => (job.seq(), Some(AppJobError::ReadOnly)),
            AppJob::SetDefault { seq, id } if !listed(id) => {
                (seq, Some(AppJobError::UnknownProfile))
            }
            AppJob::SetDefault { seq, id } => {
                let next = self.sanitized(profiles).with_default(id);
                (seq, self.save(next))
            }
            AppJob::SetConnectOnLaunch { seq, on } => {
                let base = self.sanitized(profiles);
                if on && base.default_profile().is_none() {
                    (seq, Some(AppJobError::NoDefault))
                } else {
                    (seq, self.save(base.with_connect_on_launch(on)))
                }
            }
            AppJob::AddTrusted { seq, ssid } => {
                let base = self.sanitized(profiles);
                match base.trusted().with(ssid) {
                    Ok(list) => (seq, self.save(base.with_trusted(list))),
                    Err(SsidError::Duplicate) => (seq, Some(AppJobError::Duplicate)),
                    Err(_) => (seq, Some(AppJobError::ListFull)),
                }
            }
            AppJob::RemoveTrusted { seq, ssid } => {
                let base = self.sanitized(profiles);
                if base.trusted().contains(&ssid) {
                    let list = base.trusted().without(&ssid);
                    (seq, self.save(base.with_trusted(list)))
                } else {
                    (seq, None)
                }
            }
            AppJob::SetDisconnectOnTrusted { seq, on } => {
                let base = self.sanitized(profiles);
                (seq, self.save(base.with_disconnect_on_trusted(on)))
            }
            AppJob::SetHotkey { seq, shortcut } => {
                let base = self.sanitized(profiles);
                (seq, self.save(base.with_hotkey(shortcut)))
            }
            AppJob::SetShowInDock { seq, on } => {
                let base = self.sanitized(profiles);
                (seq, self.save(base.with_show_in_dock(on)))
            }
        };
        self.snapshot(Some(seq), error)
    }

    /// The report after a Profile job's `result` (see the module docs).
    pub fn after_job(&mut self, result: &JobResult) -> Option<AppSnapshot> {
        match result.outcome {
            Outcome::Loaded => {
                if let Err(e) = self.repo.reload() {
                    tracing::warn!(event = "app_settings_load_failed", error = %e);
                }
                Some(self.snapshot(None, None))
            }
            Outcome::Saved { .. }
            | Outcome::Duplicated(_)
            | Outcome::Deleted { .. }
            | Outcome::Imported(_)
                if result.read_only.is_none() =>
            {
                let stored = self.repo.get().default_profile()?;
                if result.list.iter().any(|p| p.id() == stored) {
                    return None;
                }
                tracing::info!(event = "app_settings_default_cleared", profile_id = %stored);
                let error = self.save(self.repo.get().without_default());
                Some(self.snapshot(None, error))
            }
            _ => None,
        }
    }
}
