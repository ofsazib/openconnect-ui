//! Opens the Profile store at `~/Library/Application Support/<bundle id>/profiles.toml`.
//! [`data_dir`] names the same directory for the Reconnect policy's cancelled-drop marker
//! (`reconnect.toml`, task 010); the app settings (`settings.toml`, task 022,
//! `crate::app_settings`) are in it too.
//!
//! The directory is created with mode 0700 when missing and set to 0700 when it exists with
//! another mode; a symlink or a non-directory there is refused. Store and directory calls are
//! synchronous file I/O: the Agent opens the store at start-up, before the event loop; later
//! reads and writes run on the `settings-worker` thread (task 011).

use std::fs::{self, DirBuilder, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};

use ocui_core::profile::{Profile, ProfileStore};

use crate::platform::{self, HomeError};

const DIR_MODE: u32 = 0o700;

/// Why the store's directory could not be prepared. Holds no path (it contains the user name).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OpenError {
    /// `HOME` is unusable.
    #[error(transparent)]
    Home(#[from] HomeError),
    /// The Profile directory could not be created or checked.
    #[error("cannot prepare the Profile directory: {0}")]
    Dir(io::ErrorKind),
}

/// `<app_support>/<bundle id>`.
#[must_use]
pub fn profile_dir(app_support: &Path) -> PathBuf {
    app_support.join(ocui_core::BUNDLE_ID)
}

/// Makes `dir` a real directory with mode 0700: creates it when missing (its parent must exist),
/// sets the mode when it differs. When another process creates it between the check and the
/// create (`AlreadyExists`; two launches at once, task 037), the entry it made is checked like
/// one that was there before.
///
/// # Errors
///
/// `NotADirectory` for a symlink or a non-directory; the I/O error of a failed create or chmod.
pub fn ensure_private_dir(dir: &Path) -> io::Result<()> {
    match fs::symlink_metadata(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            match DirBuilder::new().mode(DIR_MODE).create(dir) {
                Ok(()) => fs::set_permissions(dir, Permissions::from_mode(DIR_MODE)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    existing_private_dir(dir, &fs::symlink_metadata(dir)?)
                }
                Err(e) => Err(e),
            }
        }
        Err(e) => Err(e),
        Ok(meta) => existing_private_dir(dir, &meta),
    }
}

/// An existing entry at `dir` (its `lstat` is `meta`): a directory gets mode 0700; anything else
/// (a symlink, a file, a socket) is `NotADirectory`.
fn existing_private_dir(dir: &Path, meta: &fs::Metadata) -> io::Result<()> {
    if !meta.file_type().is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    if meta.permissions().mode() & 0o7777 == DIR_MODE {
        Ok(())
    } else {
        fs::set_permissions(dir, Permissions::from_mode(DIR_MODE))
    }
}

/// Prepares `<app_support>/<bundle id>` and opens its store.
///
/// # Errors
///
/// [`OpenError::Dir`] when the directory cannot be prepared.
pub fn open_store(app_support: &Path) -> Result<ProfileStore, OpenError> {
    let dir = profile_dir(app_support);
    ensure_private_dir(&dir).map_err(|e| OpenError::Dir(e.kind()))?;
    Ok(ProfileStore::open(&dir))
}

/// Logs the outcome: `profiles_loaded` with the count, or `profiles_load_failed` /
/// `profiles_open_failed` with the error's text (line, field and reason; no value, no path).
pub fn log_outcome(result: &Result<ProfileStore, OpenError>) {
    match result {
        Ok(store) => match store.load_error() {
            None => tracing::info!(event = "profiles_loaded", count = store.list().len()),
            Some(e) => tracing::error!(event = "profiles_load_failed", error = %e),
        },
        Err(e) => tracing::error!(event = "profiles_open_failed", error = %e),
    }
}

/// The Profiles the menu lists, and whether they could not be read (closed list): an open store
/// with no load error (a missing file is zero Profiles) → its Profiles, `false`; every other
/// result (a store whose file failed to load, for any `LoadError`; an `OpenError`) → none,
/// `true`.
#[must_use]
pub fn menu_profiles(result: &Result<ProfileStore, OpenError>) -> (Vec<Profile>, bool) {
    match result {
        Ok(store) if store.load_error().is_none() => (store.list().to_vec(), false),
        _ => (Vec::new(), true),
    }
}

/// `<app_support>/<bundle id>` from `HOME` (the Reconnect policy keeps its cancelled-drop
/// marker there); `None` when `HOME` is unusable.
#[must_use]
pub fn data_dir() -> Option<PathBuf> {
    platform::app_support_dir()
        .ok()
        .map(|base| profile_dir(&base))
}

/// Start-up: resolves the directory from `HOME`, opens the store and logs the outcome.
///
/// # Errors
///
/// [`OpenError`] when `HOME` is unusable or the directory cannot be prepared.
pub fn open_at_startup() -> Result<ProfileStore, OpenError> {
    let result = platform::app_support_dir()
        .map_err(OpenError::from)
        .and_then(|base| open_store(&base));
    log_outcome(&result);
    result
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;
    use std::sync::{Arc, Mutex};

    use ocui_core::profile::{FILE_NAME, MAX_FILE_BYTES, ProfileInput, SCHEMA_VERSION};

    // `SCHEMA_VERSION + 1` (the first unsupported version) cannot overflow.
    const _: () = assert!(SCHEMA_VERSION < i64::MAX);

    use super::*;

    fn mode(p: &Path) -> u32 {
        fs::metadata(p).unwrap().permissions().mode() & 0o7777
    }

    #[test]
    fn profile_path_ends_in_bundle_id() {
        let path = profile_dir(Path::new("/x/Library/Application Support")).join(FILE_NAME);
        assert!(
            path.ends_with("dev.ofsazib.openconnect-ui/profiles.toml"),
            "{}",
            path.display()
        );
    }

    #[test]
    fn ensure_private_dir_cases() {
        let base = tempfile::tempdir().unwrap();
        let fresh = base.path().join("fresh");
        ensure_private_dir(&fresh).unwrap();
        assert_eq!(mode(&fresh), 0o700);

        let wide = base.path().join("wide");
        fs::create_dir(&wide).unwrap();
        fs::set_permissions(&wide, Permissions::from_mode(0o755)).unwrap();
        ensure_private_dir(&wide).unwrap();
        assert_eq!(mode(&wide), 0o700);

        let link = base.path().join("link");
        std::os::unix::fs::symlink(&fresh, &link).unwrap();
        assert_eq!(
            ensure_private_dir(&link).unwrap_err().kind(),
            io::ErrorKind::NotADirectory
        );
        let file = base.path().join("file");
        fs::write(&file, "x").unwrap();
        assert_eq!(
            ensure_private_dir(&file).unwrap_err().kind(),
            io::ErrorKind::NotADirectory
        );
        assert_eq!(
            ensure_private_dir(&base.path().join("no/parent"))
                .unwrap_err()
                .kind(),
            io::ErrorKind::NotFound
        );
    }

    /// Task 037: many threads preparing one missing directory at the same moment all succeed
    /// (the losers of the create see `AlreadyExists` and check the winner's directory), 20 times.
    #[test]
    fn ensure_private_dir_concurrent_create() {
        for i in 0..20 {
            let base = tempfile::tempdir().unwrap();
            let dir = std::sync::Arc::new(base.path().join("data"));
            let gate = std::sync::Arc::new(std::sync::Barrier::new(8));
            let handles: Vec<_> = (0..8)
                .map(|_| {
                    let (dir, gate) = (dir.clone(), gate.clone());
                    std::thread::spawn(move || {
                        gate.wait();
                        ensure_private_dir(&dir).map_err(|e| e.kind())
                    })
                })
                .collect();
            for h in handles {
                assert_eq!(h.join().unwrap(), Ok(()), "iteration {i}");
            }
            assert_eq!(mode(&dir), 0o700, "iteration {i}");
        }
    }

    /// The entry another process made between the check and the create is checked like any
    /// existing one: a directory gets 0700, anything else is `NotADirectory`.
    #[test]
    fn existing_entry_after_a_lost_create() {
        let base = tempfile::tempdir().unwrap();
        let wide = base.path().join("wide");
        fs::create_dir(&wide).unwrap();
        fs::set_permissions(&wide, Permissions::from_mode(0o755)).unwrap();
        existing_private_dir(&wide, &fs::symlink_metadata(&wide).unwrap()).unwrap();
        assert_eq!(mode(&wide), 0o700);
        let file = base.path().join("file");
        fs::write(&file, "x").unwrap();
        let link = base.path().join("link");
        std::os::unix::fs::symlink(&wide, &link).unwrap();
        let sock = base.path().join("sock");
        let _l = std::os::unix::net::UnixListener::bind(&sock).unwrap();
        for p in [&file, &link, &sock] {
            assert_eq!(
                existing_private_dir(p, &fs::symlink_metadata(p).unwrap())
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::NotADirectory,
                "{}",
                p.display()
            );
        }
    }

    #[test]
    fn open_store_creates_private_dir_and_file() {
        let base = tempfile::tempdir().unwrap();
        let mut store = open_store(base.path()).unwrap();
        store
            .add(&ProfileInput {
                name: "Work".into(),
                server_url: "vpn.example.com".into(),
                username: "u".into(),
                ..ProfileInput::default()
            })
            .unwrap();
        let dir = profile_dir(base.path());
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&dir.join(FILE_NAME)), 0o600);
    }

    #[derive(Clone, Default)]
    struct Buf(Arc<Mutex<Vec<u8>>>);

    impl io::Write for Buf {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn captured(f: impl FnOnce()) -> String {
        let buf = Buf::default();
        let writer = buf.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(move || writer.clone())
            .with_ansi(false)
            .finish();
        tracing::subscriber::with_default(subscriber, f);
        String::from_utf8(buf.0.lock().unwrap().clone()).unwrap()
    }

    #[test]
    fn load_failure_log_has_line_and_field_only() {
        let base = tempfile::tempdir().unwrap();
        let dir = profile_dir(base.path());
        ensure_private_dir(&dir).unwrap();
        let text = "schema_version = 1\n[[profile]]\nid = \"3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f\"\nname = \"MarkerName\"\nusername = \"markeruser\"\nauth_group = \"MarkerGroup\"\nserver_url = \"http://MARKERHOST.example\"\n";
        fs::write(dir.join(FILE_NAME), text).unwrap();
        let log = captured(|| log_outcome(&open_store(base.path())));
        assert!(log.contains("profiles_load_failed"), "{log}");
        assert!(log.contains("line 7"), "{log}");
        assert!(log.contains("server_url"), "{log}");
        for m in ["markerhost", "markeruser", "markergroup", "markername"] {
            assert!(!log.to_lowercase().contains(m), "{m}: {log}");
        }
        assert!(!log.contains(&base.path().display().to_string()), "{log}");
        assert_eq!(fs::read_to_string(dir.join(FILE_NAME)).unwrap(), text);
    }

    /// T49 (task 009 F7): every start-up outcome → the menu's Profiles.
    #[test]
    fn menu_profiles_outcomes() {
        let with_file = |text: Option<&[u8]>| {
            let base = tempfile::tempdir().unwrap();
            let dir = profile_dir(base.path());
            ensure_private_dir(&dir).unwrap();
            if let Some(t) = text {
                fs::write(dir.join(FILE_NAME), t).unwrap();
            }
            let r = menu_profiles(&open_store(base.path()));
            (r.0.len(), r.1)
        };
        assert_eq!(with_file(None), (0, false));
        let mut three = String::from("schema_version = 1\n");
        for (i, name) in ["A", "B", "C"].iter().enumerate() {
            let _ = write!(
                three,
                "[[profile]]\nid = \"3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7{i}\"\nname = \"{name}\"\nusername = \"u\"\nserver_url = \"vpn.example.com\"\n"
            );
        }
        assert_eq!(with_file(Some(three.as_bytes())), (3, false));
        assert_eq!(with_file(Some(b"schema_version = = 1")), (0, true));
        let bad_field = "schema_version = 1\n[[profile]]\nid = \"3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f\"\nname = \"A\"\nusername = \"u\"\nserver_url = \"http://x.example\"\n";
        assert_eq!(with_file(Some(bad_field.as_bytes())), (0, true));
        let newer = format!("schema_version = {}\n", SCHEMA_VERSION + 1);
        assert_eq!(with_file(Some(newer.as_bytes())), (0, true));
        let at_cap = vec![b'#'; usize::try_from(MAX_FILE_BYTES).unwrap()];
        assert_eq!(with_file(Some(&at_cap)), (0, false));
        let big = vec![b'#'; usize::try_from(MAX_FILE_BYTES).unwrap() + 1];
        assert_eq!(with_file(Some(&big)), (0, true));

        let base = tempfile::tempdir().unwrap();
        let dir = profile_dir(base.path());
        ensure_private_dir(&dir).unwrap();
        fs::create_dir(dir.join(FILE_NAME)).unwrap();
        assert_eq!(menu_profiles(&open_store(base.path())), (Vec::new(), true));

        for err in [
            OpenError::Dir(io::ErrorKind::NotADirectory),
            OpenError::Home(HomeError),
        ] {
            assert_eq!(menu_profiles(&Err(err)), (Vec::new(), true), "{err:?}");
        }
    }

    #[test]
    fn loaded_store_logs_its_count() {
        let base = tempfile::tempdir().unwrap();
        let log = captured(|| log_outcome(&open_store(base.path())));
        assert!(
            log.contains("profiles_loaded") && log.contains("count=0"),
            "{log}"
        );
        let log = captured(|| log_outcome(&Err(OpenError::Dir(io::ErrorKind::NotADirectory))));
        assert!(log.contains("profiles_open_failed"), "{log}");
    }
}
