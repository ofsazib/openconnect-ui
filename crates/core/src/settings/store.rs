//! The app settings store: `settings.toml` in a directory the caller passes in (the Agent passes
//! `~/Library/Application Support/<bundle id>/`, the Profile store's directory).
//!
//! Like 001's Profile store, the store is `Writable` (it holds the loaded settings) or
//! `ReadOnly` (the file could not be read). In `ReadOnly`, [`SettingsStore::save`] returns
//! [`SettingsStoreError::ReadOnly`] before any I/O, so a file that failed to load is not written;
//! [`SettingsStore::reload`] leaves that state once the file loads. A missing file is the
//! defaults. The read refuses a path whose `symlink_metadata` is not a regular file (a symlink,
//! directory, FIFO …), reads through the opened handle at most 64 KiB + 1 bytes, and checks the
//! handle's own metadata again. A save writes temp file [`TEMP_FILE_NAME`] (created with
//! `O_EXCL`, mode 0600) → fsync → rename over `settings.toml` → fsync of the directory; a save
//! that fails before the rename leaves the old file and the old settings.

use std::fmt;
use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{self, Read as _, Write as _};
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};

use super::codec::{SettingsLoadError, decode, encode};
use super::{AppSettings, FILE_NAME, MAX_FILE_BYTES, TEMP_FILE_NAME};

const FILE_MODE: u32 = 0o600;

/// Why a save was refused or failed (closed list). No variant holds a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SettingsStoreError {
    /// `settings.toml` failed to load; nothing is written until a reload succeeds.
    #[error("settings.toml could not be read; it is not written until it loads")]
    ReadOnly,
    /// The save failed with this I/O error kind.
    #[error("cannot write settings.toml: {0}")]
    Io(io::ErrorKind),
}

/// A point of the save where a test makes it fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SaveStage {
    AfterTempWrite,
    Rename,
    DirSync,
}

enum State {
    Writable(AppSettings),
    ReadOnly(SettingsLoadError),
}

/// The settings of one directory's `settings.toml` (see the module docs).
pub struct SettingsStore {
    dir: PathBuf,
    state: State,
    #[cfg(test)]
    fail_at: Option<SaveStage>,
}

impl fmt::Debug for SettingsStore {
    /// Prints the state only: the directory path holds the user's home.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.state {
            State::Writable(s) => write!(f, "SettingsStore(writable, {s:?})"),
            State::ReadOnly(e) => write!(f, "SettingsStore(read-only: {e:?})"),
        }
    }
}

fn read_file(path: &Path) -> Result<AppSettings, SettingsLoadError> {
    let io = |e: io::Error| SettingsLoadError::Io(e.kind());
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(AppSettings::default()),
        Err(e) => return Err(io(e)),
    };
    if !meta.file_type().is_file() {
        return Err(SettingsLoadError::NotRegularFile);
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(SettingsLoadError::TooLarge);
    }
    let file = File::open(path).map_err(io)?;
    if !file.metadata().map_err(io)?.file_type().is_file() {
        return Err(SettingsLoadError::NotRegularFile);
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(io)?;
    decode(&bytes)
}

impl SettingsStore {
    /// Opens the store of `dir`: a missing file is the defaults; a file that fails to load makes
    /// the store read-only ([`SettingsStore::load_error`]). Never writes.
    #[must_use]
    pub fn open(dir: &Path) -> Self {
        let mut store = Self {
            dir: dir.to_path_buf(),
            state: State::Writable(AppSettings::default()),
            #[cfg(test)]
            fail_at: None,
        };
        let _ = store.reload();
        store
    }

    /// Reads the file again: on success the store is writable with the file's settings; on
    /// failure it is read-only and the file is left as it is.
    ///
    /// # Errors
    ///
    /// The [`SettingsLoadError`] of the failed load.
    pub fn reload(&mut self) -> Result<(), SettingsLoadError> {
        match read_file(&self.dir.join(FILE_NAME)) {
            Ok(s) => {
                self.state = State::Writable(s);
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
    pub const fn load_error(&self) -> Option<&SettingsLoadError> {
        match &self.state {
            State::Writable(_) => None,
            State::ReadOnly(e) => Some(e),
        }
    }

    /// The settings (a copy); the defaults while read-only.
    #[must_use]
    pub fn get(&self) -> AppSettings {
        match &self.state {
            State::Writable(s) => s.clone(),
            State::ReadOnly(_) => AppSettings::default(),
        }
    }

    /// Saves `settings` (see the module docs).
    ///
    /// # Errors
    ///
    /// `ReadOnly` (before any I/O), or the `Io` kind of the step that failed.
    pub fn save(&mut self, settings: AppSettings) -> Result<(), SettingsStoreError> {
        if self.load_error().is_some() {
            return Err(SettingsStoreError::ReadOnly);
        }
        match self.write_atomic(encode(&settings).as_bytes()) {
            Ok(()) => {
                self.state = State::Writable(settings);
                Ok(())
            }
            Err((renamed, kind)) => {
                if renamed {
                    self.state = State::Writable(settings);
                }
                Err(SettingsStoreError::Io(kind))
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

    /// The temp-file write; `Err((renamed, kind))`, `renamed` when the new file is in place.
    fn write_atomic(&self, bytes: &[u8]) -> Result<(), (bool, io::ErrorKind)> {
        let tmp = self.dir.join(TEMP_FILE_NAME);
        match fs::remove_file(&tmp) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err((false, e.kind())),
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
            self.inject(SaveStage::Rename)?;
            fs::rename(&tmp, self.dir.join(FILE_NAME))
        })();
        if let Err(e) = written {
            let _ = fs::remove_file(&tmp);
            return Err((false, e.kind()));
        }
        (|| -> io::Result<()> {
            self.inject(SaveStage::DirSync)?;
            File::open(&self.dir)?.sync_all()
        })()
        .map_err(|e| (true, e.kind()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::ProfileId;

    fn id() -> ProfileId {
        ProfileId::parse("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1").unwrap()
    }

    /// T9: the save is atomic with mode 0600.
    #[test]
    fn save_is_atomic_mode_0600() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = SettingsStore::open(dir.path());
        store.save(AppSettings::new(id(), true)).unwrap();
        let path = dir.path().join(FILE_NAME);
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(!dir.path().join(TEMP_FILE_NAME).exists());
        assert_eq!(
            SettingsStore::open(dir.path()).get(),
            AppSettings::new(id(), true)
        );
    }

    /// T9: a save interrupted before the rename keeps the old file and settings.
    #[test]
    fn interrupted_save_keeps_old_file() {
        for stage in [SaveStage::AfterTempWrite, SaveStage::Rename] {
            let dir = tempfile::tempdir().unwrap();
            let mut store = SettingsStore::open(dir.path());
            store.save(AppSettings::new(id(), false)).unwrap();
            let old = fs::read(dir.path().join(FILE_NAME)).unwrap();
            store.fail_at = Some(stage);
            assert_eq!(
                store.save(AppSettings::default()),
                Err(SettingsStoreError::Io(io::ErrorKind::Other))
            );
            assert_eq!(
                fs::read(dir.path().join(FILE_NAME)).unwrap(),
                old,
                "{stage:?}"
            );
            assert_eq!(store.get(), AppSettings::new(id(), false));
            assert!(!dir.path().join(TEMP_FILE_NAME).exists());
        }
    }

    /// A failed directory fsync keeps the new settings (the file is in place).
    #[test]
    fn dir_sync_failure_keeps_new_settings() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = SettingsStore::open(dir.path());
        store.fail_at = Some(SaveStage::DirSync);
        assert_eq!(
            store.save(AppSettings::new(id(), true)),
            Err(SettingsStoreError::Io(io::ErrorKind::Other))
        );
        assert_eq!(store.get(), AppSettings::new(id(), true));
        assert_eq!(SettingsStore::open(dir.path()).get(), store.get());
    }
}
