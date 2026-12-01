//! The Profile store: `profiles.toml` in a directory the caller passes in (the Agent passes
//! `~/Library/Application Support/<bundle id>/`).
//!
//! The store is `Writable` (it holds the loaded list) or `ReadOnly` (the file could not be read).
//! In `ReadOnly` every write returns [`StoreError::ReadOnly`] before any I/O, so a file that
//! failed to load is not written by the store; [`ProfileStore::reload`] leaves that state once
//! the file loads. Each successful write saves the whole new list: temp file
//! [`TEMP_FILE_NAME`] (created with `O_EXCL`, mode 0600) → fsync → rename over `profiles.toml`
//! → fsync of the directory. A write that fails before the rename leaves the old file and the
//! old in-memory list. Writes take `&mut self`; the store assumes one Agent process.

use std::fmt;
use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{self, Read as _, Write as _};
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};

use super::codec::{LoadError, decode, encode};
use super::field::{Field, FieldError, Reason};
use super::model::{Profile, ProfileFields, ProfileId, ProfileInput};
use super::text::{MAX_NAME_CHARS, ProfileName};
use super::{FILE_NAME, MAX_FILE_BYTES, MAX_PROFILES};

/// The temp file a save writes before renaming it over `profiles.toml`. Load does not read it; a
/// save removes a leftover one first.
pub const TEMP_FILE_NAME: &str = ".profiles.toml.tmp";

const FILE_MODE: u32 = 0o600;

/// Why a store write was refused or failed (closed list). No variant holds a field value or a
/// path.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum StoreError {
    /// `profiles.toml` failed to load; nothing is written until a reload succeeds.
    #[error("profiles.toml could not be read; the store is read-only until a reload succeeds")]
    ReadOnly,
    /// A field was refused (including `name` already used, ignoring case).
    #[error("{0}")]
    Invalid(FieldError),
    /// The store already holds 100 Profiles.
    #[error("at most 100 Profiles")]
    TooManyProfiles,
    /// No Profile has this id.
    #[error("no Profile with id {0}")]
    NotFound(ProfileId),
    /// The save failed with this I/O error kind.
    #[error("cannot write profiles.toml: {0}")]
    Io(io::ErrorKind),
    /// The serialiser refused the list.
    #[error("cannot write profiles.toml")]
    Encode,
}

impl From<FieldError> for StoreError {
    fn from(e: FieldError) -> Self {
        Self::Invalid(e)
    }
}

/// A point of the save where a test makes it fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SaveStage {
    AfterTempWrite,
    AfterTempSync,
    Rename,
    DirSync,
}

enum SaveFail {
    /// The old file is in place.
    BeforeRename(io::ErrorKind),
    /// The new file is in place; only the directory fsync failed.
    AfterRename(io::ErrorKind),
}

enum State {
    Writable(Vec<Profile>),
    ReadOnly(LoadError),
}

/// The Profiles of one directory's `profiles.toml` (see the module docs).
pub struct ProfileStore {
    dir: PathBuf,
    state: State,
    #[cfg(test)]
    fail_at: Option<SaveStage>,
    #[cfg(test)]
    saves: usize,
}

impl fmt::Debug for ProfileStore {
    /// Prints the state and count only: the directory path holds the user's home.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.state {
            State::Writable(list) => write!(f, "ProfileStore(writable, {} Profiles)", list.len()),
            State::ReadOnly(e) => write!(f, "ProfileStore(read-only: {e:?})"),
        }
    }
}

fn read_file(path: &Path) -> Result<Vec<Profile>, LoadError> {
    let io = |e: io::Error| LoadError::Io(e.kind());
    let meta = match fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io(e)),
    };
    if !meta.is_file() {
        return Err(LoadError::NotRegularFile);
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(LoadError::TooLarge);
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(io)?
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(io)?;
    decode(&bytes)
}

fn name_taken(list: &[Profile], name: &ProfileName, except: Option<ProfileId>) -> bool {
    let key = name.key();
    list.iter()
        .any(|p| Some(p.id()) != except && p.fields().name().key() == key)
}

/// `"<base> copy"`, then `"<base> copy 2"`, `"<base> copy 3"` …: the first not taken, with the
/// base cut so the name stays within 64 chars.
fn copy_name(list: &[Profile], source: &ProfileName) -> Option<ProfileName> {
    (1..=MAX_PROFILES + 1).find_map(|n| {
        let suffix = if n == 1 {
            " copy".to_owned()
        } else {
            format!(" copy {n}")
        };
        let room = MAX_NAME_CHARS - suffix.chars().count();
        let base: String = source.as_str().chars().take(room).collect();
        let name = ProfileName::try_from(format!("{base}{suffix}").as_str()).ok()?;
        (!name_taken(list, &name, None)).then_some(name)
    })
}

impl ProfileStore {
    /// Opens the store of `dir`: a missing `profiles.toml` is zero Profiles; a file that fails
    /// to load makes the store read-only ([`ProfileStore::load_error`]). Never writes.
    #[must_use]
    pub fn open(dir: &Path) -> Self {
        let mut store = Self {
            dir: dir.to_path_buf(),
            state: State::Writable(Vec::new()),
            #[cfg(test)]
            fail_at: None,
            #[cfg(test)]
            saves: 0,
        };
        let _ = store.reload();
        store
    }

    /// Reads the file again: on success the store is writable with the file's list; on failure
    /// it is read-only and the file is left as it is.
    ///
    /// # Errors
    ///
    /// The [`LoadError`] of the failed load.
    pub fn reload(&mut self) -> Result<(), LoadError> {
        match read_file(&self.dir.join(FILE_NAME)) {
            Ok(list) => {
                self.state = State::Writable(list);
                Ok(())
            }
            Err(e) => {
                self.state = State::ReadOnly(e.clone());
                Err(e)
            }
        }
    }

    /// Why the last load failed, while the store is read-only.
    #[must_use]
    pub const fn load_error(&self) -> Option<&LoadError> {
        match &self.state {
            State::Writable(_) => None,
            State::ReadOnly(e) => Some(e),
        }
    }

    /// The Profiles, in file order; empty while read-only.
    #[must_use]
    pub fn list(&self) -> &[Profile] {
        match &self.state {
            State::Writable(list) => list,
            State::ReadOnly(_) => &[],
        }
    }

    /// The Profile with `id`; `None` while read-only.
    #[must_use]
    pub fn get(&self, id: ProfileId) -> Option<&Profile> {
        self.list().iter().find(|p| p.id() == id)
    }

    fn writable(&self) -> Result<&[Profile], StoreError> {
        match &self.state {
            State::Writable(list) => Ok(list),
            State::ReadOnly(_) => Err(StoreError::ReadOnly),
        }
    }

    fn index_of(list: &[Profile], id: ProfileId) -> Result<usize, StoreError> {
        list.iter()
            .position(|p| p.id() == id)
            .ok_or(StoreError::NotFound(id))
    }

    /// Adds a Profile with a new v4 id and saves.
    ///
    /// # Errors
    ///
    /// `ReadOnly`, `TooManyProfiles`, `Invalid` (a refused field or a name already used), `Io`, `Encode`.
    pub fn add(&mut self, input: &ProfileInput) -> Result<ProfileId, StoreError> {
        let list = self.writable()?;
        if list.len() >= MAX_PROFILES {
            return Err(StoreError::TooManyProfiles);
        }
        let fields = ProfileFields::parse(input)?;
        if name_taken(list, fields.name(), None) {
            return Err(FieldError::new(Field::Name, Reason::NotUnique).into());
        }
        let id = ProfileId::new_v4();
        let mut new = list.to_vec();
        new.push(Profile::new(id, fields));
        self.commit(new)?;
        Ok(id)
    }

    /// Replaces the fields of Profile `id` (the id is kept) and saves.
    ///
    /// # Errors
    ///
    /// `ReadOnly`, `NotFound`, `Invalid`, `Io`, `Encode`.
    pub fn update(&mut self, id: ProfileId, input: &ProfileInput) -> Result<(), StoreError> {
        let list = self.writable()?;
        let at = Self::index_of(list, id)?;
        let fields = ProfileFields::parse(input)?;
        if name_taken(list, fields.name(), Some(id)) {
            return Err(FieldError::new(Field::Name, Reason::NotUnique).into());
        }
        let mut new = list.to_vec();
        new[at] = Profile::new(id, fields);
        self.commit(new)
    }

    /// Removes Profile `id` and saves.
    ///
    /// # Errors
    ///
    /// `ReadOnly`, `NotFound`, `Io`, `Encode`.
    pub fn delete(&mut self, id: ProfileId) -> Result<(), StoreError> {
        let list = self.writable()?;
        let at = Self::index_of(list, id)?;
        let mut new = list.to_vec();
        new.remove(at);
        self.commit(new)
    }

    /// Appends a copy of Profile `id` with a new v4 id and the name `"<name> copy"` (or
    /// `"<name> copy N"`), and saves.
    ///
    /// # Errors
    ///
    /// `ReadOnly`, `NotFound`, `TooManyProfiles`, `Io`, `Encode`.
    pub fn duplicate(&mut self, id: ProfileId) -> Result<ProfileId, StoreError> {
        let list = self.writable()?;
        let at = Self::index_of(list, id)?;
        if list.len() >= MAX_PROFILES {
            return Err(StoreError::TooManyProfiles);
        }
        let source = list[at].fields();
        let name = copy_name(list, source.name()).ok_or(StoreError::TooManyProfiles)?;
        let new_id = ProfileId::new_v4();
        let mut new = list.to_vec();
        new.push(Profile::new(new_id, source.with_name(name)));
        self.commit(new)?;
        Ok(new_id)
    }

    /// Adds every input of `inputs`, each with a new v4 id, in one save (task 033's import):
    /// every input is validated, names must be unused by the list and by each other (ignoring
    /// case), and the list must stay within 100 Profiles, before anything is written. All or
    /// nothing; an empty slice writes nothing.
    ///
    /// # Errors
    ///
    /// `ReadOnly`, `TooManyProfiles`, `Invalid` (the first refused field or name), `Io`,
    /// `Encode`.
    pub fn add_many(&mut self, inputs: &[ProfileInput]) -> Result<Vec<ProfileId>, StoreError> {
        let list = self.writable()?;
        if inputs.is_empty() {
            return Ok(Vec::new());
        }
        if list.len() + inputs.len() > MAX_PROFILES {
            return Err(StoreError::TooManyProfiles);
        }
        let mut new = list.to_vec();
        let mut ids = Vec::with_capacity(inputs.len());
        for input in inputs {
            let fields = ProfileFields::parse(input)?;
            if name_taken(&new, fields.name(), None) {
                return Err(FieldError::new(Field::Name, Reason::NotUnique).into());
            }
            let id = ProfileId::new_v4();
            ids.push(id);
            new.push(Profile::new(id, fields));
        }
        self.commit(new)?;
        Ok(ids)
    }

    fn commit(&mut self, new: Vec<Profile>) -> Result<(), StoreError> {
        #[cfg(test)]
        {
            self.saves += 1;
        }
        let text = encode(&new).map_err(|_| StoreError::Encode)?;
        match self.write_atomic(text.as_bytes()) {
            Ok(()) => {
                self.state = State::Writable(new);
                Ok(())
            }
            Err(SaveFail::BeforeRename(kind)) => Err(StoreError::Io(kind)),
            Err(SaveFail::AfterRename(kind)) => {
                self.state = State::Writable(new);
                Err(StoreError::Io(kind))
            }
        }
    }

    #[cfg(test)]
    fn inject(&self, stage: SaveStage) -> io::Result<()> {
        if self.fail_at == Some(stage) {
            Err(io::Error::other("injected"))
        } else {
            Ok(())
        }
    }

    #[cfg(not(test))]
    #[allow(clippy::unused_self, reason = "the test build reads self.fail_at")]
    #[allow(clippy::unnecessary_wraps, reason = "the test build returns errors")]
    fn inject(&self, _stage: SaveStage) -> io::Result<()> {
        Ok(())
    }

    fn write_atomic(&self, bytes: &[u8]) -> Result<(), SaveFail> {
        let tmp = self.dir.join(TEMP_FILE_NAME);
        let before = |e: io::Error| SaveFail::BeforeRename(e.kind());
        match fs::remove_file(&tmp) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(before(e)),
        }
        let written = (|| -> io::Result<()> {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(FILE_MODE)
                .open(&tmp)?;
            file.set_permissions(Permissions::from_mode(FILE_MODE))?;
            file.write_all(bytes)?;
            self.inject(SaveStage::AfterTempWrite)?;
            file.sync_all()?;
            self.inject(SaveStage::AfterTempSync)?;
            self.inject(SaveStage::Rename)?;
            fs::rename(&tmp, self.dir.join(FILE_NAME))
        })();
        if let Err(e) = written {
            let _ = fs::remove_file(&tmp);
            return Err(before(e));
        }
        (|| -> io::Result<()> {
            self.inject(SaveStage::DirSync)?;
            File::open(&self.dir)?.sync_all()
        })()
        .map_err(|e| SaveFail::AfterRename(e.kind()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(name: &str) -> ProfileInput {
        ProfileInput {
            name: name.into(),
            server_url: "vpn.example.com".into(),
            username: "u".into(),
            ..ProfileInput::default()
        }
    }

    fn store_with_one() -> (tempfile::TempDir, ProfileStore, Vec<u8>) {
        let dir = tempfile::tempdir().unwrap();
        let mut store = ProfileStore::open(dir.path());
        store.add(&input("Old")).unwrap();
        let bytes = fs::read(dir.path().join(FILE_NAME)).unwrap();
        (dir, store, bytes)
    }

    #[test]
    fn interrupted_save_keeps_the_old_file() {
        for stage in [
            SaveStage::AfterTempWrite,
            SaveStage::AfterTempSync,
            SaveStage::Rename,
        ] {
            let (dir, mut store, old) = store_with_one();
            let old_list = store.list().to_vec();
            store.fail_at = Some(stage);
            assert_eq!(
                store.add(&input("New")),
                Err(StoreError::Io(io::ErrorKind::Other)),
                "{stage:?}"
            );
            assert_eq!(fs::read(dir.path().join(FILE_NAME)).unwrap(), old);
            assert_eq!(store.list(), old_list.as_slice());
            assert!(!dir.path().join(TEMP_FILE_NAME).exists(), "{stage:?}");
            assert_eq!(ProfileStore::open(dir.path()).list(), old_list.as_slice());
        }
    }

    #[test]
    fn dir_sync_failure_keeps_new_list() {
        let (dir, mut store, _) = store_with_one();
        store.fail_at = Some(SaveStage::DirSync);
        assert_eq!(
            store.add(&input("New")),
            Err(StoreError::Io(io::ErrorKind::Other))
        );
        assert_eq!(store.list().len(), 2);
        assert_eq!(ProfileStore::open(dir.path()).list(), store.list());
    }

    /// T40: `add_many` saves once, all or nothing.
    #[test]
    fn add_many_is_one_save_all_or_nothing() {
        let (dir, mut store, old) = store_with_one();
        let saves = store.saves;
        let ids = store
            .add_many(&[input("A"), input("B"), input("C")])
            .unwrap();
        assert_eq!(ids.len(), 3);
        assert_eq!(store.saves, saves + 1);
        let names: Vec<_> = ProfileStore::open(dir.path())
            .list()
            .iter()
            .map(|p| p.fields().name().as_str().to_owned())
            .collect();
        assert_eq!(names, ["Old", "A", "B", "C"]);
        assert_ne!(fs::read(dir.path().join(FILE_NAME)).unwrap(), old);

        let (dir, mut store, old) = store_with_one();
        let old_list = store.list().to_vec();
        store.fail_at = Some(SaveStage::Rename);
        assert_eq!(
            store.add_many(&[input("A"), input("B")]),
            Err(StoreError::Io(io::ErrorKind::Other))
        );
        assert_eq!(fs::read(dir.path().join(FILE_NAME)).unwrap(), old);
        assert_eq!(store.list(), old_list.as_slice());

        let (dir, mut store, old) = store_with_one();
        let saves = store.saves;
        for (batch, err) in [
            (
                vec![input("old")],
                StoreError::Invalid(FieldError::new(Field::Name, Reason::NotUnique)),
            ),
            (
                vec![input("A"), input("a")],
                StoreError::Invalid(FieldError::new(Field::Name, Reason::NotUnique)),
            ),
            (
                vec![
                    input("A"),
                    ProfileInput {
                        username: String::new(),
                        ..input("B")
                    },
                ],
                StoreError::Invalid(FieldError::new(Field::Username, Reason::Empty)),
            ),
        ] {
            assert_eq!(store.add_many(&batch), Err(err));
        }
        assert_eq!(store.add_many(&[]), Ok(Vec::new()));
        assert_eq!(store.saves, saves);
        assert_eq!(fs::read(dir.path().join(FILE_NAME)).unwrap(), old);
    }

    /// T40: the cap and the empty slice.
    #[test]
    fn add_many_cap_and_empty() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = ProfileStore::open(dir.path());
        assert_eq!(store.add_many(&[]), Ok(Vec::new()));
        assert_eq!(store.saves, 0);
        assert!(!dir.path().join(FILE_NAME).exists());
        let first: Vec<_> = (0..98).map(|i| input(&format!("p{i}"))).collect();
        store.add_many(&first).unwrap();
        let three: Vec<_> = (0..3).map(|i| input(&format!("n{i}"))).collect();
        assert_eq!(store.add_many(&three), Err(StoreError::TooManyProfiles));
        assert_eq!(store.list().len(), 98);
        assert_eq!(store.add_many(&three[..2]).unwrap().len(), 2);
        assert_eq!(store.list().len(), 100);
    }

    #[test]
    fn copy_name_is_bounded_and_truncates_on_char_boundaries() {
        let long = ProfileName::try_from("é".repeat(64).as_str()).unwrap();
        let name = copy_name(&[], &long).unwrap();
        assert_eq!(name.as_str().chars().count(), 64);
        assert!(name.as_str().ends_with(" copy"));
    }
}
