//! The Settings window's worker (task 011): runs every store and Keychain call of the window on
//! its own thread, [`WORKER_THREAD`], one [`Job`] at a time and in order, and sends each
//! [`JobResult`] back as [`UiMsg::SettingsDone`].
//!
//! [`WorkerCore`] holds the rules (no thread):
//!
//! - `Save`: the retry list first; then 001 `add` / `update` (a refusal → `SaveRefused`, and no
//!   Keychain call); then the [`KeychainPlan`] (closed list): `Keep` → nothing; `Set` →
//!   `set(id, saved username)`; `Remove` → `delete(id, saved username)`; `Move { old, password }`
//!   → the password (the typed one, or `get(id, old)`; `NotFound` there means nothing to move),
//!   `set` under the saved username, `delete(id, old)`, `delete_cookie(id)`; `DropOld { old }` →
//!   `delete(id, old)`, `delete_cookie(id)`. A failed `get` (other than `NotFound`) or `set` of a
//!   move deletes nothing of `old` (it may be the only copy) but still deletes the cookie. Then
//!   `has_password(id, saved username)` for the checkbox.
//! - `Save`'s `server_fingerprint` is never the form's: `FingerprintPlan::Keep` writes the pin the
//!   Profile has in the store when the job runs (`None` for a new Profile), `Clear` writes `None`
//!   (task 013).
//! - `Pin` (task 013, the trust flow's job): no retry list; the Profile missing → `Gone`; its
//!   server or stored pin not the one the user saw → `Changed`; else 001 `update` with the new
//!   pin → `Pinned`, or `Store(e)`. A refusal writes nothing.
//! - `Delete`: the retry list; 001 `delete` (a refusal → no Keychain call); then
//!   `delete_all_for_profile(id)` of that id only.
//! - `Forget`: the retry list; `delete_all_for_profile(id)`; `has_password`.
//! - `Duplicate`: 001 `duplicate` only. `Load`: 001 `reload`. `Status`: `has_password`.
//!
//! A `NotFound` from a delete means done. A Keychain delete that fails for another reason is
//! kept in the retry list ([`StaleItem`]) and tried again at the start of each later `Save`,
//! `Delete` and `Forget`; the list lives in this process only. The list never deletes a live
//! account's password: a successful `set(id, u)` takes `Password(id, u)` off the list, and a
//! retry takes off without a Keychain call each entry whose item is live (`Password(id, u)`
//! while Profile `id` is saved with username `u`; `AllOf(id)` while Profile `id` is listed).
//! `Cookie(id)` is always retried (Known limit 13). Log lines carry Profile ids and
//! error kinds, never a name, username, server or password.

use std::io;
use std::sync::Arc;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use ocui_core::credentials::{CredentialError, CredentialStore, Password};
use ocui_core::profile::{
    Fingerprint, LoadError, Profile, ProfileId, ProfileInput, ProfileStore, ServerUrl, StoreError,
    Username,
};
use ocui_core::settings_model::{
    FingerprintPlan, Job, JobResult, KeychainOp, KeychainOutcome, KeychainPlan, Outcome,
    PasswordStatus, PinRefusal, ReadOnlyCause, SaveTarget,
};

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
}

/// The error kind tag of a log line (closed list).
const fn kind(e: CredentialError) -> &'static str {
    match e {
        CredentialError::NotFound => "not_found",
        CredentialError::Locked => "locked",
        CredentialError::AccessDenied => "access_denied",
        CredentialError::InvalidInput(_) => "invalid_input",
        CredentialError::InvalidCookie(_) => "invalid_cookie",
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
            if p.fields().server_url() != server
                || p.fields().server_fingerprint() != expected =>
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
            };
            r.is_err()
        });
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
            },
            Job::Save {
                target,
                mut input,
                keychain,
                fingerprint,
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
                self.save(target, &input, keychain, repo, creds)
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
                Outcome::Forgot { id, result, status }
            }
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
        plan: KeychainPlan,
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
            };
        };
        let keychain = self.apply(id, &username, plan, creds);
        Outcome::Saved {
            id,
            status: status_of(creds.has_password(id, &username)),
            keychain,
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
}

/// Whether a retry entry's item belongs to a live account of `profiles` (closed table over
/// [`StaleItem`]): `Password(id, u)` when Profile `id` is saved with username `u`; `AllOf(id)`
/// when Profile `id` is still listed; `Cookie(id)` never (the worker can't tell an old Session
/// cookie from one a later connect saved: Known limit 13).
fn is_live(item: &StaleItem, profiles: &[Profile]) -> bool {
    let saved = |id: ProfileId| profiles.iter().find(|p| p.id() == id);
    match item {
        StaleItem::Password(id, u) => saved(*id).is_some_and(|p| p.fields().username() == u),
        StaleItem::AllOf(id) => saved(*id).is_some(),
        StaleItem::Cookie(_) => false,
    }
}

fn saved_username(repo: &dyn ProfileRepo, id: ProfileId) -> Option<Username> {
    repo.list()
        .into_iter()
        .find(|p| p.id() == id)
        .map(|p| p.fields().username().clone())
}

/// The running worker: a sender and its thread.
#[derive(Debug)]
pub struct SettingsWorker {
    tx: mpsc::Sender<Job>,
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
        creds: Arc<dyn CredentialStore>,
        sink: Arc<dyn UiSink>,
    ) -> io::Result<Self> {
        let (tx, rx) = mpsc::channel::<Job>();
        let dispatch = tracing::dispatcher::get_default(Clone::clone);
        let thread = thread::Builder::new()
            .name(WORKER_THREAD.to_owned())
            .spawn(move || {
                tracing::dispatcher::with_default(&dispatch, || {
                    let mut repo = repo;
                    let mut core = WorkerCore::new();
                    for job in rx {
                        let result = core.run(job, repo.as_mut(), creds.as_ref());
                        let _ = sink.send(UiMsg::SettingsDone(Box::new(result)));
                    }
                    core
                })
            })?;
        Ok(Self { tx, thread })
    }

    /// Queues `job` without blocking; `false` when the thread has ended.
    #[must_use]
    pub fn send(&self, job: Job) -> bool {
        self.tx.send(job).is_ok()
    }

    /// Stops taking jobs, lets the thread run the queued ones and returns its state; `None` when
    /// the thread panicked.
    #[must_use]
    pub fn finish(self) -> Option<WorkerCore> {
        drop(self.tx);
        self.thread.join().ok()
    }
}
