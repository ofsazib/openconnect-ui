//! The macOS Keychain adapter of [`CredentialStore`]: generic-password items through the
//! Security framework's `SecItem*` calls (the safe API of `security-framework`).
//!
//! Every call names the one keychain the store holds (search, update and delete through
//! `kSecMatchSearchList`, add through `kSecUseKeychain`), so production ([`KeychainStore::login`])
//! and tests ([`KeychainStore::in_file`]) run the same code. OS errors become a
//! [`CredentialError`] through [`map_status`] on the status code; the OS's message text is never
//! read.

use std::fmt;
use std::path::Path;

use core_foundation::data::CFData;
use objc2::MainThreadMarker;
use ocui_core::credentials::{
    AccountName, CredentialError, CredentialStore, KEYCHAIN_SERVICE, Password, belongs_to,
    item_label, map_status, status,
};
use ocui_core::profile::{ProfileId, Username};
use ocui_core::redact::ExposeSecret;
use security_framework::base::Error as SecError;
use security_framework::item::{
    ItemAddOptions, ItemAddValue, ItemClass, ItemSearchOptions, ItemUpdateOptions, ItemUpdateValue,
    Limit, Location, SearchResult, update_item,
};
use security_framework::os::macos::keychain::SecKeychain;

/// A [`CredentialStore`] over one macOS keychain. Calls block and can show a macOS prompt: run
/// them on a worker thread. In debug builds each call panics on the main thread.
pub struct KeychainStore {
    keychain: SecKeychain,
}

impl KeychainStore {
    /// The store over the user's default keychain (the login keychain unless the user changed the
    /// default).
    ///
    /// # Errors
    ///
    /// The OS status of `SecKeychainCopyDefault`, mapped by [`map_status`].
    pub fn login() -> Result<Self, CredentialError> {
        let keychain = SecKeychain::default().map_err(to_error)?;
        Ok(Self { keychain })
    }

    /// The store over the keychain file at `path` (which must exist); tests use it with a
    /// throwaway keychain so they never touch the login keychain.
    ///
    /// # Errors
    ///
    /// The OS status of `SecKeychainOpen`, mapped by [`map_status`].
    pub fn in_file(path: &Path) -> Result<Self, CredentialError> {
        let keychain = SecKeychain::open(path).map_err(to_error)?;
        Ok(Self { keychain })
    }

    /// The query of one generic-password item of our service in our keychain.
    fn query(&self, account: Option<&AccountName>) -> ItemSearchOptions {
        let mut q = ItemSearchOptions::new();
        q.class(ItemClass::generic_password())
            .service(KEYCHAIN_SERVICE)
            .keychains(std::slice::from_ref(&self.keychain));
        if let Some(account) = account {
            q.account(account.as_str());
        }
        q
    }

    fn add(&self, id: ProfileId, account: &AccountName, data: &[u8]) -> Result<(), SecError> {
        let mut add = ItemAddOptions::new(ItemAddValue::Data {
            class: ItemClass::generic_password(),
            data: CFData::from_buffer(data),
        });
        add.set_service(KEYCHAIN_SERVICE)
            .set_account_name(account.as_str())
            .set_label(item_label(id))
            .set_location(Location::FileKeychain(self.keychain.clone()));
        add.add()
    }

    fn get_inner(&self, account: &AccountName) -> Result<Password, Fail> {
        let mut q = self.query(Some(account));
        q.load_data(true).limit(Limit::Max(1));
        let mut found = q.search().map_err(Fail::os)?;
        match (found.pop(), found.is_empty()) {
            (Some(SearchResult::Data(bytes)), true) => {
                Password::from_utf8(bytes).map_err(Fail::from)
            }
            // Any other result shape: refused as an unknown OS answer.
            _ => Err(Fail::from(CredentialError::Other(0))),
        }
    }

    fn set_inner(
        &self,
        id: ProfileId,
        account: &AccountName,
        password: &Password,
    ) -> Result<(), Fail> {
        let data = password.expose_secret().as_bytes();
        match self.add(id, account, data) {
            Ok(()) => return Ok(()),
            Err(e) if e.code() == status::DUPLICATE_ITEM => {}
            Err(e) => return Err(Fail::os(e)),
        }
        let mut update = ItemUpdateOptions::new();
        update
            .set_value(ItemUpdateValue::Data(CFData::from_buffer(data)))
            .set_label(item_label(id));
        match update_item(&self.query(Some(account)), &update) {
            Ok(()) => Ok(()),
            // Deleted between the add and the update: add once more, never loop.
            Err(e) if e.code() == status::ITEM_NOT_FOUND => {
                self.add(id, account, data).map_err(Fail::os)
            }
            Err(e) => Err(Fail::os(e)),
        }
    }

    fn delete_all_inner(&self, id: ProfileId) -> Result<usize, Fail> {
        let mut q = self.query(None);
        q.load_attributes(true).limit(Limit::All);
        let found = match q.search() {
            Ok(found) => found,
            Err(e) if e.code() == status::ITEM_NOT_FOUND => return Ok(0),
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
            let mut one = self.query(None);
            one.account(&account);
            match one.delete() {
                Ok(()) => removed += 1,
                Err(e) if e.code() == status::ITEM_NOT_FOUND => {}
                Err(e) => return Err(Fail::os(e)),
            }
        }
        Ok(removed)
    }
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

/// The log outcome tag of an error (closed list).
const fn outcome(e: CredentialError) -> &'static str {
    match e {
        CredentialError::NotFound => "not_found",
        CredentialError::Locked => "locked",
        CredentialError::AccessDenied => "access_denied",
        CredentialError::InvalidInput(_) => "invalid_input",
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
    match removed {
        Some(removed) => {
            tracing::debug!(event = "keychain", op, profile_id = %id, outcome, code, removed);
        }
        None => tracing::debug!(event = "keychain", op, profile_id = %id, outcome, code),
    }
}

impl CredentialStore for KeychainStore {
    fn get(&self, id: ProfileId, username: &Username) -> Result<Password, CredentialError> {
        off_main_thread();
        let r = self.get_inner(&AccountName::new(id, username));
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
        let r = self.set_inner(id, &AccountName::new(id, username), password);
        log_call("set", id, r.as_ref().map(|()| None));
        r.map_err(|f| f.error)
    }

    fn delete(&self, id: ProfileId, username: &Username) -> Result<(), CredentialError> {
        off_main_thread();
        let account = AccountName::new(id, username);
        let r = self.query(Some(&account)).delete().map_err(Fail::os);
        log_call("delete", id, r.as_ref().map(|()| None));
        r.map_err(|f| f.error)
    }

    fn delete_all_for_profile(&self, id: ProfileId) -> Result<usize, CredentialError> {
        off_main_thread();
        let r = self.delete_all_inner(id);
        log_call("delete_all", id, r.as_ref().map(|n| Some(*n)));
        r.map_err(|f| f.error)
    }
}

impl fmt::Debug for KeychainStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("KeychainStore")
    }
}
