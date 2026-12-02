//! The macOS Keychain adapter of [`CredentialStore`]: generic-password items through the
//! Security framework's `SecItem*` calls (the safe API of `security-framework`). Passwords,
//! Session cookies (task 008) and TOTP records (task 019) go through the same get / set / delete
//! code; only the account, label and data rule differ.
//!
//! Every call names one keychain (search, update and delete through `kSecMatchSearchList`, add
//! through `kSecUseKeychain`), so production ([`KeychainStore::login`]) and tests
//! ([`KeychainStore::in_file`]) run the same code. An add whose `kSecUseKeychain` does not resolve
//! lands in the default keychain (the OS's fallback), so a store only names a keychain that is the
//! default or that resolved when it was built:
//!
//! - [`KeychainStore::login`] names the current default keychain, fetched again on each call (the
//!   fallback and the named keychain are then the same keychain, unless the user changes the
//!   default between the fetch and the add);
//! - [`KeychainStore::in_file`] unlocks the file with its password before it returns, which makes
//!   the OS open the keychain's database; a path that is not a regular file, or a file the OS can't
//!   open as a keychain, is refused with a [`KeychainOpenError`].
//!
//! The store calls of the whole process run one at a time (one process-wide lock held for
//! the whole call): the Security framework's file-keychain code deadlocked when four threads of
//! one process deleted, added and updated one item of one keychain at once (task 004 round 2, 3
//! of 51 runs). Overlapping calls from other processes are handled in
//! `set` (see `set_inner`): a bounded number of calls, chosen by the conflict statuses.
//!
//! OS errors become a [`CredentialError`] through [`map_status`] on the status code; the OS's
//! message text is never read.

use std::fmt;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use core_foundation::data::CFData;
use objc2::MainThreadMarker;
use ocui_core::credentials::{
    AccountName, CredentialError, CredentialStore, KEYCHAIN_SERVICE, Password, SessionCookie,
    belongs_to, cookie_label, item_label, map_status, status, totp_label,
};
use ocui_core::profile::{ProfileId, Username};
use ocui_core::redact::Zeroizing;
use ocui_core::redact::{ExposeSecret, SecretString};
use ocui_core::totp::{TotpSecret, record};
use security_framework::base::Error as SecError;
use security_framework::item::{
    ItemAddOptions, ItemAddValue, ItemClass, ItemSearchOptions, ItemUpdateOptions, ItemUpdateValue,
    Limit, Location, SearchResult, update_item,
};
use security_framework::os::macos::keychain::SecKeychain;

/// A [`CredentialStore`] over one macOS keychain. Calls block and can show a macOS prompt: run
/// them on a worker thread. In debug builds each call panics on the main thread. The calls of all
/// stores in the process run one at a time, so a call that waits on a prompt holds the others.
pub struct KeychainStore {
    target: Target,
}

/// The keychain a store names (closed set; each variant is built only by its constructor).
enum Target {
    /// The user's default keychain, fetched with `SecKeychainCopyDefault` on each call.
    Default,
    /// A keychain file that [`KeychainStore::in_file`] opened and unlocked.
    File(SecKeychain),
}

/// Why [`KeychainStore::in_file`] refused a keychain file. Holds no path and no password.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum KeychainOpenError {
    /// The path does not resolve (`canonicalize` fails: missing, empty, a dangling link) or names
    /// something other than a regular file (a directory, a device).
    #[error("keychain path is not an existing regular file")]
    NotAFile,
    /// The OS refused to open or unlock the file as a keychain (its status code; e.g.
    /// `errSecInvalidKeychain` -25295 for a file that is not a keychain).
    #[error("keychain file refused by the OS: {0}")]
    Os(i32),
}

impl KeychainStore {
    /// The store over the user's default keychain (the login keychain unless the user changed the
    /// default). Each call fetches the default again, so an add can only land in the keychain the
    /// call names.
    ///
    /// # Errors
    ///
    /// The OS status of `SecKeychainCopyDefault` (for example no default keychain), mapped by
    /// [`map_status`].
    pub fn login() -> Result<Self, CredentialError> {
        SecKeychain::default().map_err(to_error)?;
        Ok(Self {
            target: Target::Default,
        })
    }

    /// The store over the keychain file at `path`; tests use it with a throwaway keychain so they
    /// never touch the login keychain. The path is made absolute (`canonicalize`), must name a
    /// regular file, and is opened and unlocked with `password` before the store exists: the
    /// unlock makes the OS open the keychain's database, so a file the OS can't use as a keychain
    /// is refused here, before any write. (On a keychain that is already unlocked the OS does not
    /// check `password`.)
    ///
    /// # Errors
    ///
    /// [`KeychainOpenError::NotAFile`] when `path` does not resolve to a regular file;
    /// [`KeychainOpenError::Os`] with the status of `SecKeychainOpen` or `SecKeychainUnlock`.
    pub fn in_file(path: &Path, password: &SecretString) -> Result<Self, KeychainOpenError> {
        let path = std::fs::canonicalize(path).map_err(|_| KeychainOpenError::NotAFile)?;
        let is_file = std::fs::metadata(&path).is_ok_and(|m| m.is_file());
        if !is_file {
            return Err(KeychainOpenError::NotAFile);
        }
        let mut keychain = SecKeychain::open(&path).map_err(|e| KeychainOpenError::Os(e.code()))?;
        keychain
            .unlock(Some(password.expose_secret()))
            .map_err(|e| KeychainOpenError::Os(e.code()))?;
        Ok(Self {
            target: Target::File(keychain),
        })
    }

    /// The keychain this call names.
    fn keychain(&self) -> Result<SecKeychain, Fail> {
        match &self.target {
            Target::Default => SecKeychain::default().map_err(Fail::os),
            Target::File(keychain) => Ok(keychain.clone()),
        }
    }

    /// The data of the one item of `account`.
    fn get_inner(&self, account: &AccountName) -> Result<Vec<u8>, Fail> {
        let kc = self.keychain()?;
        let mut q = query(&kc, Some(account));
        q.load_data(true).limit(Limit::Max(1));
        let mut found = q.search().map_err(Fail::os)?;
        match (found.pop(), found.is_empty()) {
            (Some(SearchResult::Data(bytes)), true) => Ok(bytes),
            // Any other result shape: refused as an unknown OS answer.
            _ => Err(Fail::from(CredentialError::Other(0))),
        }
    }

    /// Up to [`SET_CALLS`] `SecItem` calls, each picked by the last one's status (closed list):
    /// an add that finds a duplicate is followed by an update; an add or update that finds the
    /// item gone (a delete by another process during the call; [`is_gone`]) is followed by an
    /// add. Any other status ends `set` with that status; so does the last call's conflict.
    fn set_inner(&self, account: &AccountName, label: &str, data: &[u8]) -> Result<(), Fail> {
        let kc = self.keychain()?;
        let call = |step: Step| match step {
            Step::Add => add_item(&kc, label, account, data),
            Step::Update => {
                let mut update = ItemUpdateOptions::new();
                update
                    .set_value(ItemUpdateValue::Data(CFData::from_buffer(data)))
                    .set_label(label);
                update_item(&query(&kc, Some(account)), &update)
            }
        };
        let mut step = Step::Add;
        // Replaced by a real OS status in the first pass (SET_CALLS > 0).
        let mut last = Fail::from(CredentialError::Other(0));
        for _ in 0..SET_CALLS {
            let e = match call(step) {
                Ok(()) => return Ok(()),
                Err(e) => e,
            };
            let Some(next) = next_step(step, e.code()) else {
                return Err(Fail::os(e));
            };
            step = next;
            last = Fail::os(e);
        }
        Err(last)
    }

    /// Whether an item of `account` exists, by an attribute-only search (no item data is
    /// loaded, so the secret never enters the process for this call).
    fn exists_inner(&self, account: &AccountName) -> Result<bool, Fail> {
        let kc = self.keychain()?;
        let mut q = query(&kc, Some(account));
        q.load_attributes(true).limit(Limit::Max(1));
        match q.search() {
            Ok(found) => Ok(!found.is_empty()),
            Err(e) if is_gone(e.code()) => Ok(false),
            Err(e) => Err(Fail::os(e)),
        }
    }

    fn delete_inner(&self, account: &AccountName) -> Result<(), Fail> {
        let kc = self.keychain()?;
        query(&kc, Some(account)).delete().map_err(Fail::os)
    }

    fn delete_all_inner(&self, id: ProfileId) -> Result<usize, Fail> {
        let kc = self.keychain()?;
        let mut q = query(&kc, None);
        q.load_attributes(true).limit(Limit::All);
        let found = match q.search() {
            Ok(found) => found,
            Err(e) if is_gone(e.code()) => return Ok(0),
            Err(e) => return Err(Fail::os(e)),
        };
        let mut removed = 0;
        for item in &found {
            let Some(account) = account_of(item) else {
                continue;
            };
            if !belongs_to(&account, id) {
                continue;
            }
            let mut one = query(&kc, None);
            one.account(&account);
            match one.delete() {
                Ok(()) => removed += 1,
                Err(e) if is_gone(e.code()) => {}
                Err(e) => return Err(Fail::os(e)),
            }
        }
        Ok(removed)
    }

    /// Every item of the service in this keychain (task 029.01): one attribute search, then
    /// each found account deleted by service and account (gone in between → not counted).
    fn delete_every_inner(&self) -> Result<usize, Fail> {
        let kc = self.keychain()?;
        let mut q = query(&kc, None);
        q.load_attributes(true).limit(Limit::All);
        let found = match q.search() {
            Ok(found) => found,
            Err(e) if is_gone(e.code()) => return Ok(0),
            Err(e) => return Err(Fail::os(e)),
        };
        let mut removed = 0;
        for item in &found {
            let Some(account) = account_of(item) else {
                continue;
            };
            let mut one = query(&kc, None);
            one.account(&account);
            match one.delete() {
                Ok(()) => removed += 1,
                Err(e) if is_gone(e.code()) => {}
                Err(e) => return Err(Fail::os(e)),
            }
        }
        Ok(removed)
    }
}

/// The most `SecItem` calls one `set` makes.
const SET_CALLS: usize = 4;

/// The `SecItem` call a `set` makes next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Add,
    Update,
}

/// The call `set` makes after `step` failed with `code` (closed list): an add's duplicate → update;
/// gone ([`is_gone`]) after either → add; every other code → `None` (`set` ends with it).
fn next_step(step: Step, code: i32) -> Option<Step> {
    match step {
        Step::Add if code == status::DUPLICATE_ITEM => Some(Step::Update),
        _ if is_gone(code) => Some(Step::Add),
        _ => None,
    }
}

/// The query of one generic-password item of our service in `keychain` only.
fn query(keychain: &SecKeychain, account: Option<&AccountName>) -> ItemSearchOptions {
    let mut q = ItemSearchOptions::new();
    q.class(ItemClass::generic_password())
        .service(KEYCHAIN_SERVICE)
        .keychains(std::slice::from_ref(keychain));
    if let Some(account) = account {
        q.account(account.as_str());
    }
    q
}

fn add_item(
    keychain: &SecKeychain,
    label: &str,
    account: &AccountName,
    data: &[u8],
) -> Result<(), SecError> {
    let mut add = ItemAddOptions::new(ItemAddValue::Data {
        class: ItemClass::generic_password(),
        data: CFData::from_buffer(data),
    });
    add.set_service(KEYCHAIN_SERVICE)
        .set_account_name(account.as_str())
        .set_label(label)
        .set_location(Location::FileKeychain(keychain.clone()));
    add.add()
}

/// The item is not there (never was, or an overlapping delete removed it during the call): the
/// statuses [`map_status`] maps to [`CredentialError::NotFound`].
fn is_gone(code: i32) -> bool {
    map_status(code) == CredentialError::NotFound
}

/// The `acct` attribute of an attributes result; `None` for every other shape. The result is
/// never formatted (its `Debug` prints item data).
fn account_of(item: &SearchResult) -> Option<String> {
    item.simplify_dict()?.remove("acct")
}

fn to_error(e: SecError) -> CredentialError {
    map_status(e.code())
}

/// A failed call: the [`CredentialError`] the caller gets and the OS status code the debug log
/// keeps (`0` when the failure is not an OS status).
struct Fail {
    error: CredentialError,
    code: i32,
}

impl Fail {
    fn os(e: SecError) -> Self {
        Self {
            error: map_status(e.code()),
            code: e.code(),
        }
    }
}

impl From<CredentialError> for Fail {
    fn from(error: CredentialError) -> Self {
        Self { error, code: 0 }
    }
}

/// In debug builds, panics when called on the main thread (Keychain calls block and can prompt).
fn off_main_thread() {
    debug_assert!(
        MainThreadMarker::new().is_none(),
        "Keychain call on the main thread"
    );
}

/// The process-wide lock every store call holds for its whole run, across all stores (the only
/// lock of this module; nothing else is locked while it is held).
static KEYCHAIN_CALLS: Mutex<()> = Mutex::new(());

/// Waits for and takes [`KEYCHAIN_CALLS`]. The lock guards no data, so a poisoned lock (a call
/// that panicked) is taken as is.
fn one_call_at_a_time() -> MutexGuard<'static, ()> {
    KEYCHAIN_CALLS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// The log outcome tag of an error (closed list).
const fn outcome(e: CredentialError) -> &'static str {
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

/// Logs one call: `op`, the Profile id, the outcome tag and the OS status code (and `removed`
/// for `delete_all`). No username, account name, label or password is a field.
fn log_call(op: &'static str, id: ProfileId, r: Result<Option<usize>, &Fail>) {
    let (outcome, code, removed) = match r {
        Ok(removed) => ("ok", 0, removed),
        Err(f) => (outcome(f.error), f.code, None),
    };
    if let Some(removed) = removed {
        tracing::debug!(event = "keychain", op, profile_id = %id, outcome, code, removed);
    } else {
        tracing::debug!(event = "keychain", op, profile_id = %id, outcome, code);
    }
}

impl CredentialStore for KeychainStore {
    fn get(&self, id: ProfileId, username: &Username) -> Result<Password, CredentialError> {
        off_main_thread();
        let _one = one_call_at_a_time();
        let r = self
            .get_inner(&AccountName::new(id, username))
            .and_then(|bytes| Password::from_utf8(bytes).map_err(Fail::from));
        log_call("get", id, r.as_ref().map(|_| None));
        r.map_err(|f| f.error)
    }

    fn set(
        &self,
        id: ProfileId,
        username: &Username,
        password: &Password,
    ) -> Result<(), CredentialError> {
        off_main_thread();
        let _one = one_call_at_a_time();
        let r = self.set_inner(
            &AccountName::new(id, username),
            &item_label(id),
            password.expose_secret().as_bytes(),
        );
        log_call("set", id, r.as_ref().map(|()| None));
        r.map_err(|f| f.error)
    }

    /// The attribute-only lookup of `exists_inner` (task 011): no item data is loaded.
    fn has_password(&self, id: ProfileId, username: &Username) -> Result<bool, CredentialError> {
        off_main_thread();
        let _one = one_call_at_a_time();
        let r = self.exists_inner(&AccountName::new(id, username));
        log_call("has_password", id, r.as_ref().map(|_| None));
        r.map_err(|f| f.error)
    }

    fn delete(&self, id: ProfileId, username: &Username) -> Result<(), CredentialError> {
        off_main_thread();
        let _one = one_call_at_a_time();
        let r = self.delete_inner(&AccountName::new(id, username));
        log_call("delete", id, r.as_ref().map(|()| None));
        r.map_err(|f| f.error)
    }

    fn delete_all_for_profile(&self, id: ProfileId) -> Result<usize, CredentialError> {
        off_main_thread();
        let _one = one_call_at_a_time();
        let r = self.delete_all_inner(id);
        log_call("delete_all", id, r.as_ref().map(|n| Some(*n)));
        r.map_err(|f| f.error)
    }

    fn delete_all_items(&self) -> Result<usize, CredentialError> {
        off_main_thread();
        let _one = one_call_at_a_time();
        let r = self.delete_every_inner();
        match &r {
            Ok(n) => tracing::debug!(
                event = "keychain",
                op = "delete_all_items",
                outcome = "ok",
                removed = *n
            ),
            Err(f) => tracing::debug!(
                event = "keychain",
                op = "delete_all_items",
                outcome = outcome(f.error),
                code = f.code
            ),
        }
        r.map_err(|f| f.error)
    }

    fn get_cookie(&self, id: ProfileId) -> Result<SessionCookie, CredentialError> {
        off_main_thread();
        let _one = one_call_at_a_time();
        let r = self
            .get_inner(&AccountName::session_cookie(id))
            .and_then(|bytes| {
                SessionCookie::from_vec(bytes)
                    .map_err(|rule| Fail::from(CredentialError::InvalidCookie(rule)))
            });
        log_call("get_cookie", id, r.as_ref().map(|_| None));
        r.map_err(|f| f.error)
    }

    fn set_cookie(&self, id: ProfileId, cookie: &SessionCookie) -> Result<(), CredentialError> {
        off_main_thread();
        let _one = one_call_at_a_time();
        let r = self.set_inner(
            &AccountName::session_cookie(id),
            &cookie_label(id),
            cookie.expose_secret().as_bytes(),
        );
        log_call("set_cookie", id, r.as_ref().map(|()| None));
        r.map_err(|f| f.error)
    }

    fn delete_cookie(&self, id: ProfileId) -> Result<(), CredentialError> {
        off_main_thread();
        let _one = one_call_at_a_time();
        let r = self.delete_inner(&AccountName::session_cookie(id));
        log_call("delete_cookie", id, r.as_ref().map(|()| None));
        r.map_err(|f| f.error)
    }

    /// Reads the item data into a zeroizing buffer and decodes the record (task 019).
    fn get_totp(&self, id: ProfileId) -> Result<TotpSecret, CredentialError> {
        off_main_thread();
        let _one = one_call_at_a_time();
        let r = self.get_inner(&AccountName::totp(id)).and_then(|bytes| {
            let bytes = Zeroizing::new(bytes);
            record::decode(&bytes).map_err(Fail::from)
        });
        log_call("get_totp", id, r.as_ref().map(|_| None));
        r.map_err(|f| f.error)
    }

    fn set_totp(&self, id: ProfileId, secret: &TotpSecret) -> Result<(), CredentialError> {
        off_main_thread();
        let _one = one_call_at_a_time();
        let r = record::encode(secret)
            .map_err(Fail::from)
            .and_then(|bytes| self.set_inner(&AccountName::totp(id), &totp_label(id), &bytes));
        log_call("set_totp", id, r.as_ref().map(|()| None));
        r.map_err(|f| f.error)
    }

    fn delete_totp(&self, id: ProfileId) -> Result<(), CredentialError> {
        off_main_thread();
        let _one = one_call_at_a_time();
        let r = self.delete_inner(&AccountName::totp(id));
        log_call("delete_totp", id, r.as_ref().map(|()| None));
        r.map_err(|f| f.error)
    }

    /// The attribute-only lookup of `exists_inner`: no item data is loaded.
    fn has_totp(&self, id: ProfileId) -> Result<bool, CredentialError> {
        off_main_thread();
        let _one = one_call_at_a_time();
        let r = self.exists_inner(&AccountName::totp(id));
        log_call("has_totp", id, r.as_ref().map(|_| None));
        r.map_err(|f| f.error)
    }
}

impl fmt::Debug for KeychainStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("KeychainStore")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// G6: the `set` transitions are the closed list; any other code ends `set`.
    #[test]
    fn set_transitions_closed_list() {
        const TEST_ONLY: i32 = -4242;
        let dup = status::DUPLICATE_ITEM;
        let rows = [
            (Step::Add, dup, Some(Step::Update)),
            (Step::Add, status::ITEM_NOT_FOUND, Some(Step::Add)),
            (Step::Add, status::INVALID_RECORD, Some(Step::Add)),
            (Step::Update, status::ITEM_NOT_FOUND, Some(Step::Add)),
            (Step::Update, status::INVALID_RECORD, Some(Step::Add)),
            (Step::Update, dup, None),
        ];
        for (step, code, want) in rows {
            assert_eq!(next_step(step, code), want, "{step:?} {code}");
        }
        for step in [Step::Add, Step::Update] {
            for code in [
                TEST_ONLY,
                0,
                status::AUTH_FAILED,
                status::USER_CANCELED,
                status::INTERACTION_NOT_ALLOWED,
                -25294,
                -25295,
                100_002,
            ] {
                assert_eq!(next_step(step, code), None, "{step:?} {code}");
            }
        }
        const { assert!(SET_CALLS == 4) };
    }
}
