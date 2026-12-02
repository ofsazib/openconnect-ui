//! Task 011 test fakes: a credential store that records each call (and can fail or stall one
//! operation), and a Profile repo over a real `ProfileStore` in a temp dir that records writes
//! (and can refuse or stall them).

#![allow(
    dead_code,
    reason = "each test binary uses a part of the support module"
)]

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};

use agent::runtime::settings_worker::ProfileRepo;
use ocui_core::credentials::{
    CredentialError, CredentialStore, MemoryCredentialStore, Password, SessionCookie,
};
use ocui_core::profile::{
    LoadError, Profile, ProfileId, ProfileInput, ProfileStore, StoreError, Username,
};
use ocui_core::settings_model::ReadOnlyCause;

/// A gate one call waits on until it is opened; it records that a call is waiting.
#[derive(Default)]
pub struct Gate {
    state: Mutex<(bool, bool)>,
    cv: Condvar,
}

impl Gate {
    /// A closed gate.
    pub fn closed() -> Arc<Self> {
        Arc::new(Self::default())
    }
    /// Blocks until opened; marks "entered" first.
    pub fn pass(&self) {
        let mut s = self.state.lock().unwrap();
        s.1 = true;
        self.cv.notify_all();
        while !s.0 {
            s = self.cv.wait(s).unwrap();
        }
    }
    /// Waits until a call is blocked at the gate.
    pub fn wait_entered(&self) {
        let mut s = self.state.lock().unwrap();
        while !s.1 {
            s = self.cv.wait(s).unwrap();
        }
    }
    /// Opens the gate.
    pub fn open(&self) {
        self.state.lock().unwrap().0 = true;
        self.cv.notify_all();
    }
}

/// A [`CredentialStore`] over [`MemoryCredentialStore`] that records `op(id[,username])`.
#[derive(Default)]
pub struct Recording {
    pub inner: MemoryCredentialStore,
    log: Mutex<Vec<String>>,
    threads: Mutex<Vec<(&'static str, String)>>,
    fail: Mutex<HashMap<&'static str, CredentialError>>,
    gate: Mutex<Option<(&'static str, Arc<Gate>)>>,
}

impl Recording {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }
    /// The calls so far, then clears the log.
    pub fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut *self.log.lock().unwrap())
    }
    /// Makes every later `op` call fail with `e` (until `heal`).
    pub fn fail(&self, op: &'static str, e: CredentialError) {
        self.fail.lock().unwrap().insert(op, e);
    }
    pub fn heal(&self) {
        self.fail.lock().unwrap().clear();
    }
    /// Makes the next `op` calls wait on `gate`.
    pub fn stall(&self, op: &'static str, gate: Arc<Gate>) {
        *self.gate.lock().unwrap() = Some((op, gate));
    }
    /// `(op, thread name)` of every call so far (task 012), then clears the list.
    pub fn take_threads(&self) -> Vec<(&'static str, String)> {
        std::mem::take(&mut *self.threads.lock().unwrap())
    }
    fn enter(&self, op: &'static str, entry: String) -> Result<(), CredentialError> {
        self.log.lock().unwrap().push(entry);
        let name = std::thread::current().name().unwrap_or("").to_owned();
        self.threads.lock().unwrap().push((op, name));
        let gate = self
            .gate
            .lock()
            .unwrap()
            .as_ref()
            .filter(|(o, _)| *o == op)
            .map(|(_, g)| Arc::clone(g));
        if let Some(g) = gate {
            g.pass();
        }
        match self.fail.lock().unwrap().get(op) {
            Some(e) => Err(*e),
            None => Ok(()),
        }
    }
}

pub fn call(op: &str, id: ProfileId, user: Option<&str>) -> String {
    match user {
        Some(u) => format!("{op}({id},{u})"),
        None => format!("{op}({id})"),
    }
}

impl CredentialStore for Recording {
    fn get(&self, id: ProfileId, u: &Username) -> Result<Password, CredentialError> {
        self.enter("get", call("get", id, Some(u.as_str())))?;
        self.inner.get(id, u)
    }
    fn set(&self, id: ProfileId, u: &Username, p: &Password) -> Result<(), CredentialError> {
        self.enter("set", call("set", id, Some(u.as_str())))?;
        self.inner.set(id, u, p)
    }
    fn has_password(&self, id: ProfileId, u: &Username) -> Result<bool, CredentialError> {
        self.enter("has_password", call("has_password", id, Some(u.as_str())))?;
        self.inner.has_password(id, u)
    }
    fn delete(&self, id: ProfileId, u: &Username) -> Result<(), CredentialError> {
        self.enter("delete", call("delete", id, Some(u.as_str())))?;
        self.inner.delete(id, u)
    }
    fn delete_all_for_profile(&self, id: ProfileId) -> Result<usize, CredentialError> {
        self.enter("delete_all", call("delete_all", id, None))?;
        self.inner.delete_all_for_profile(id)
    }
    fn delete_all_items(&self) -> Result<usize, CredentialError> {
        self.enter("delete_all_items", "delete_all_items".to_owned())?;
        self.inner.delete_all_items()
    }
    fn get_cookie(&self, id: ProfileId) -> Result<SessionCookie, CredentialError> {
        self.enter("get_cookie", call("get_cookie", id, None))?;
        self.inner.get_cookie(id)
    }
    fn set_cookie(&self, id: ProfileId, c: &SessionCookie) -> Result<(), CredentialError> {
        self.enter("set_cookie", call("set_cookie", id, None))?;
        self.inner.set_cookie(id, c)
    }
    fn delete_cookie(&self, id: ProfileId) -> Result<(), CredentialError> {
        self.enter("delete_cookie", call("delete_cookie", id, None))?;
        self.inner.delete_cookie(id)
    }
    fn get_totp(&self, id: ProfileId) -> Result<ocui_core::totp::TotpSecret, CredentialError> {
        self.enter("get_totp", call("get_totp", id, None))?;
        self.inner.get_totp(id)
    }
    fn set_totp(
        &self,
        id: ProfileId,
        t: &ocui_core::totp::TotpSecret,
    ) -> Result<(), CredentialError> {
        self.enter("set_totp", call("set_totp", id, None))?;
        self.inner.set_totp(id, t)
    }
    fn delete_totp(&self, id: ProfileId) -> Result<(), CredentialError> {
        self.enter("delete_totp", call("delete_totp", id, None))?;
        self.inner.delete_totp(id)
    }
    fn has_totp(&self, id: ProfileId) -> Result<bool, CredentialError> {
        self.enter("has_totp", call("has_totp", id, None))?;
        self.inner.has_totp(id)
    }
}

/// Shared handles of a [`TempRepo`] the test keeps after moving the repo to the worker.
#[derive(Default)]
pub struct RepoProbe {
    pub log: Mutex<Vec<String>>,
    pub refuse: Mutex<Option<StoreError>>,
    pub gate: Mutex<Option<Arc<Gate>>>,
    /// A gate `list` waits on (task 033: every job's result calls `list`).
    pub list_gate: Mutex<Option<Arc<Gate>>>,
}

impl RepoProbe {
    pub fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut *self.log.lock().unwrap())
    }
}

/// A real `ProfileStore` in a temp dir, recording writes, refusing them when told.
pub struct TempRepo {
    pub dir: tempfile::TempDir,
    pub store: ProfileStore,
    pub probe: Arc<RepoProbe>,
}

impl TempRepo {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = ProfileStore::open(dir.path());
        Self {
            dir,
            store,
            probe: Arc::new(RepoProbe::default()),
        }
    }
    /// Adds a Profile directly (test set-up).
    pub fn seed(&mut self, name: &str, user: &str) -> ProfileId {
        self.store
            .add(&ProfileInput {
                name: name.into(),
                server_url: "vpn.example.com".into(),
                username: user.into(),
                ..ProfileInput::default()
            })
            .unwrap()
    }
    /// Adds a Profile with this server and stored pin directly (task 013 set-up).
    pub fn seed_with(
        &mut self,
        name: &str,
        user: &str,
        server: &str,
        pin: Option<&str>,
    ) -> ProfileId {
        self.store
            .add(&ProfileInput {
                name: name.into(),
                server_url: server.into(),
                username: user.into(),
                server_fingerprint: pin.map(Into::into),
                ..ProfileInput::default()
            })
            .unwrap()
    }
    /// Adds this Profile input directly (task 025 set-up).
    #[allow(dead_code, reason = "used by settings_worker.rs only")]
    pub fn seed_input(&mut self, input: &ProfileInput) -> ProfileId {
        self.store.add(input).unwrap()
    }
    fn write(&self, entry: String) -> Result<(), StoreError> {
        self.probe.log.lock().unwrap().push(entry);
        let gate = self.probe.gate.lock().unwrap().clone();
        if let Some(g) = gate {
            g.pass();
        }
        match self.probe.refuse.lock().unwrap().clone() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

impl ProfileRepo for TempRepo {
    fn reload(&mut self) -> Result<(), LoadError> {
        self.store.reload()
    }
    fn list(&self) -> Vec<Profile> {
        let gate = self.probe.list_gate.lock().unwrap().take();
        if let Some(g) = gate {
            g.pass();
        }
        self.store.list().to_vec()
    }
    fn read_only(&self) -> Option<ReadOnlyCause> {
        self.store.load_error().cloned().map(ReadOnlyCause::Load)
    }
    fn add(&mut self, input: &ProfileInput) -> Result<ProfileId, StoreError> {
        self.write("add".into())?;
        self.store.add(input)
    }
    fn update(&mut self, id: ProfileId, input: &ProfileInput) -> Result<(), StoreError> {
        self.write(format!("update({id})"))?;
        self.store.update(id, input)
    }
    fn delete(&mut self, id: ProfileId) -> Result<(), StoreError> {
        self.write(format!("delete({id})"))?;
        self.store.delete(id)
    }
    fn duplicate(&mut self, id: ProfileId) -> Result<ProfileId, StoreError> {
        self.write(format!("duplicate({id})"))?;
        self.store.duplicate(id)
    }
    fn add_many(&mut self, inputs: &[ProfileInput]) -> Result<Vec<ProfileId>, StoreError> {
        self.write(format!("add_many({})", inputs.len()))?;
        self.store.add_many(inputs)
    }
}
