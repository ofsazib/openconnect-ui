//! A throwaway keychain file for the Keychain adapter tests: created in a temp dir with a random
//! password, never added to the search list, removed with the dir. Every test store comes from
//! [`Throwaway::store`] (`KeychainStore::in_file`), never `KeychainStore::login`.

#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::panic,
    reason = "test helpers: each test binary uses a part, and a failed setup fails the test"
)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use agent::KeychainStore;
use core_foundation::data::CFData;
use ocui_core::credentials::KEYCHAIN_SERVICE;
use ocui_core::credentials::Password;
use ocui_core::profile::Username;
use ocui_core::redact::SecretString;
use security_framework::item::{
    ItemAddOptions, ItemAddValue, ItemClass, ItemSearchOptions, Limit, Location, SearchResult,
};
use security_framework::os::macos::keychain::{
    CreateOptions, KeychainUserInteractionLock, SecKeychain,
};
use tempfile::TempDir;

pub struct Throwaway {
    _dir: TempDir,
    path: PathBuf,
    password: SecretString,
    keychain: SecKeychain,
    _no_ui: KeychainUserInteractionLock,
}

impl Throwaway {
    /// A new unlocked keychain; Keychain user interaction is off while it lives, so a test can
    /// never block on a macOS dialog.
    pub fn new() -> Self {
        let no_ui = SecKeychain::disable_user_interaction().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ocui-test.keychain");
        let password = uuid::Uuid::new_v4().to_string();
        let keychain = CreateOptions::new()
            .password(&password)
            .create(&path)
            .unwrap();
        Self {
            _dir: dir,
            path,
            password: SecretString::from(password),
            keychain,
            _no_ui: no_ui,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The keychain's password.
    pub fn password(&self) -> &SecretString {
        &self.password
    }

    pub fn store(&self) -> KeychainStore {
        KeychainStore::in_file(&self.path, &self.password).unwrap()
    }

    /// Adds an item straight through the Security framework (outside the adapter).
    pub fn add_raw(&self, service: &str, account: &str, data: &[u8]) {
        let mut add = ItemAddOptions::new(ItemAddValue::Data {
            class: ItemClass::generic_password(),
            data: CFData::from_buffer(data),
        });
        add.set_service(service)
            .set_account_name(account)
            .set_location(Location::FileKeychain(self.keychain.clone()));
        add.add().unwrap();
    }

    fn query(&self, service: &str) -> ItemSearchOptions {
        let mut q = ItemSearchOptions::new();
        q.class(ItemClass::generic_password())
            .service(service)
            .keychains(std::slice::from_ref(&self.keychain));
        q
    }

    /// The attributes (`svce`, `acct`, `labl`, …) of every item of `service` in this keychain.
    pub fn items(&self, service: &str) -> Vec<HashMap<String, String>> {
        let mut q = self.query(service);
        q.load_attributes(true).limit(Limit::All);
        match q.search() {
            Ok(found) => found.iter().map(|r| r.simplify_dict().unwrap()).collect(),
            Err(e) if e.code() == -25300 => Vec::new(),
            Err(e) => panic!("search failed: {}", e.code()),
        }
    }

    /// The data of the one item of `service` and `account`, or `None`.
    pub fn data(&self, service: &str, account: &str) -> Option<Vec<u8>> {
        let mut q = self.query(service);
        q.account(account).load_data(true).limit(Limit::Max(1));
        match q.search() {
            Ok(mut found) => match found.pop() {
                Some(SearchResult::Data(d)) => Some(d),
                _ => panic!("unexpected result shape"),
            },
            Err(e) if e.code() == -25300 => None,
            Err(e) => panic!("search failed: {}", e.code()),
        }
    }

    /// Deletes an item straight through the Security framework (outside the adapter).
    pub fn delete_raw(&self, account: &str) {
        let mut q = self.query(KEYCHAIN_SERVICE);
        q.account(account);
        q.delete().unwrap();
    }

    /// Locks the keychain with `/usr/bin/security lock-keychain`.
    pub fn lock(&self) {
        let status = Command::new("/usr/bin/security")
            .arg("lock-keychain")
            .arg(&self.path)
            .status()
            .unwrap();
        assert!(status.success(), "lock-keychain: {status}");
    }
}

/// Runs `f` on a spawned worker thread (the adapter refuses the main thread in debug builds).
pub fn on_worker<R: Send>(f: impl FnOnce() -> R + Send) -> R {
    std::thread::scope(|s| s.spawn(f).join().unwrap())
}

/// The user's keychain search list, as `security list-keychains -d user` prints it.
pub fn user_search_list() -> String {
    let out = Command::new("/usr/bin/security")
        .args(["list-keychains", "-d", "user"])
        .output()
        .unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap()
}

/// A valid username (the test's own literal).
pub fn user(s: &str) -> Username {
    Username::try_from(s).unwrap()
}

/// A valid password (the test's own literal).
pub fn pw(s: &str) -> Password {
    Password::parse(SecretString::from(s.to_owned())).unwrap()
}
