//! The in-app uninstall's file steps (task 029.01, [`ocui_core::uninstall::AppRemover`]).
//!
//! [`MacAppRemover::remove_user_dir`] resolves its folder from the home directory and
//! [`BUNDLE_ID`] only (`<home>/Library/Application Support/<id>` or `<home>/Library/Logs/<id>`):
//! `lstat` first; absent → `Ok`; a symlink is unlinked (its target untouched); a directory is
//! removed with `remove_dir_all` (symlinks inside are unlinked, not followed); anything else is
//! unlinked.
//!
//! [`MacAppRemover::trash_app`] moves the running app (the main bundle, as the Helper install
//! finds it) to the Trash with `NSFileManager trashItemAtURL:resultingItemURL:error:`, never a
//! delete. Where the app runs from is a closed list ([`AppLocation`], D18): a bundle path with a
//! component equal to `AppTranslocation` is `Translocated` (no call: the user moves the
//! original); another absolute path whose last component is `<name>.app` is `Plain` (a mounted
//! disk image too: macOS then refuses the move, reported as `Os`); every other path is
//! `NotBundled` (no call).

use std::io;
use std::path::{Path, PathBuf};

use ocui_core::BUNDLE_ID;
use ocui_core::uninstall::{AppRemover, RemoveError, TrashError, UserDir};

/// The path component macOS's App Translocation runs a quarantined app under.
pub const TRANSLOCATION: &str = "AppTranslocation";

/// Where the running app is (closed list, D18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppLocation {
    /// A bundle at a path of its own (moved to the Trash on uninstall).
    Plain(PathBuf),
    /// A translocated copy (never moved).
    Translocated(PathBuf),
    /// Not an `.app` bundle (a `cargo run` binary).
    NotBundled,
}

/// The location of the bundle at `bundle` (module docs).
#[must_use]
pub fn app_location(bundle: &Path) -> AppLocation {
    let is_app = bundle.is_absolute()
        && bundle.file_name().is_some_and(|f| {
            let f = Path::new(f);
            f.extension().is_some_and(|e| e == "app")
                && f.file_stem().is_some_and(|s| !s.is_empty())
        });
    if !is_app {
        return AppLocation::NotBundled;
    }
    if bundle.components().any(|c| c.as_os_str() == TRANSLOCATION) {
        AppLocation::Translocated(bundle.to_path_buf())
    } else {
        AppLocation::Plain(bundle.to_path_buf())
    }
}

/// The running process's main bundle path (`NSBundle.mainBundle.bundlePath`).
fn main_bundle() -> PathBuf {
    PathBuf::from(
        objc2_foundation::NSBundle::mainBundle()
            .bundlePath()
            .to_string(),
    )
}

/// Whether the running app is a translocated copy (the confirmation's extra line).
#[must_use]
pub fn running_app_translocated() -> bool {
    matches!(app_location(&main_bundle()), AppLocation::Translocated(_))
}

/// The macOS remover.
#[derive(Debug, Clone)]
pub struct MacAppRemover {
    home: Option<PathBuf>,
    app: AppLocation,
}

impl MacAppRemover {
    /// The remover of the running app, with the home from `HOME` (absolute only).
    #[must_use]
    pub fn production() -> Self {
        Self {
            home: crate::classify_home(super::home_var()),
            app: app_location(&main_bundle()),
        }
    }

    /// Tests only: `home` as the home directory, `app` as the running app.
    #[cfg(test)]
    pub(crate) const fn with(home: Option<PathBuf>, app: AppLocation) -> Self {
        Self { home, app }
    }

    fn dir(&self, dir: UserDir) -> Option<PathBuf> {
        let base = match dir {
            UserDir::AppSupport => "Library/Application Support",
            UserDir::Logs => "Library/Logs",
        };
        self.home.as_ref().map(|h| h.join(base).join(BUNDLE_ID))
    }
}

/// Removes `path` by its own type (`lstat`): absent → done; a directory → `remove_dir_all`;
/// a symlink or any other entry → unlinked.
fn remove_entry(path: &Path) -> io::Result<()> {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let r = if meta.file_type().is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
    match r {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

impl AppRemover for MacAppRemover {
    fn remove_user_dir(&self, dir: UserDir) -> Result<(), RemoveError> {
        let path = self.dir(dir).ok_or(RemoveError::NoHome)?;
        remove_entry(&path).map_err(|_| RemoveError::Io)
    }

    fn trash_app(&self) -> Result<(), TrashError> {
        let path = match &self.app {
            AppLocation::Plain(p) => p,
            AppLocation::Translocated(_) => return Err(TrashError::Translocated),
            AppLocation::NotBundled => return Err(TrashError::NotBundled),
        };
        let url = objc2_foundation::NSURL::fileURLWithPath(&objc2_foundation::NSString::from_str(
            &path.to_string_lossy(),
        ));
        objc2_foundation::NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url, None)
            .map_err(|e| TrashError::Os(e.code()))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use super::*;

    fn write(p: &Path, text: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn remover(home: &Path) -> MacAppRemover {
        MacAppRemover::with(Some(home.to_path_buf()), AppLocation::NotBundled)
    }

    #[test]
    fn remove_user_dirs_removes_only_the_two_folders() {
        let t = tempfile::tempdir().unwrap();
        let h = t.path();
        let ours = h.join("Library/Application Support").join(BUNDLE_ID);
        let logs = h.join("Library/Logs").join(BUNDLE_ID);
        write(&ours.join("profiles.toml"), "p");
        write(&ours.join("sub/x"), "x");
        write(&logs.join("agent.log"), "l");
        let siblings = [
            h.join("Library/Application Support/other.id/f"),
            h.join("Library/Preferences/x.plist"),
            h.join("Library/Logs/other/f"),
            h.join(format!("Library/Application Support/{BUNDLE_ID}.other/f")),
        ];
        for s in &siblings {
            write(s, "keep-029-01");
        }
        let r = remover(h);
        assert_eq!(r.remove_user_dir(UserDir::AppSupport), Ok(()));
        assert_eq!(r.remove_user_dir(UserDir::Logs), Ok(()));
        assert!(fs::symlink_metadata(&ours).is_err());
        assert!(fs::symlink_metadata(&logs).is_err());
        for s in &siblings {
            assert_eq!(fs::read_to_string(s).unwrap(), "keep-029-01");
        }
    }

    #[test]
    fn symlinked_folder_is_unlinked_not_followed() {
        let t = tempfile::tempdir().unwrap();
        let h = t.path();
        let outside = h.join("outside");
        write(&outside.join("keep.txt"), "k");
        let ours = h.join("Library/Application Support").join(BUNDLE_ID);
        fs::create_dir_all(ours.parent().unwrap()).unwrap();
        symlink(&outside, &ours).unwrap();
        // A symlink inside the Logs folder to the same outside folder.
        let logs = h.join("Library/Logs").join(BUNDLE_ID);
        fs::create_dir_all(&logs).unwrap();
        symlink(&outside, logs.join("link")).unwrap();
        let r = remover(h);
        assert_eq!(r.remove_user_dir(UserDir::AppSupport), Ok(()));
        assert_eq!(r.remove_user_dir(UserDir::Logs), Ok(()));
        assert!(fs::symlink_metadata(&ours).is_err());
        assert!(fs::symlink_metadata(&logs).is_err());
        assert_eq!(fs::read_to_string(outside.join("keep.txt")).unwrap(), "k");
    }

    #[test]
    fn missing_folder_is_ok_and_a_file_is_unlinked() {
        let t = tempfile::tempdir().unwrap();
        let r = remover(t.path());
        assert_eq!(r.remove_user_dir(UserDir::AppSupport), Ok(()));
        assert_eq!(r.remove_user_dir(UserDir::Logs), Ok(()));
        let file = t.path().join("Library/Logs").join(BUNDLE_ID);
        write(&file, "f");
        assert_eq!(r.remove_user_dir(UserDir::Logs), Ok(()));
        assert!(fs::symlink_metadata(&file).is_err());
        let none = MacAppRemover::with(None, AppLocation::NotBundled);
        assert_eq!(
            none.remove_user_dir(UserDir::AppSupport),
            Err(RemoveError::NoHome)
        );
    }

    #[test]
    fn app_location_table() {
        let rows: [(&str, Option<bool>); 8] = [
            ("/Applications/OpenConnect UI.app", Some(false)),
            (
                "/private/var/folders/x/T/AppTranslocation/U/d/OpenConnect UI.app",
                Some(true),
            ),
            ("/Volumes/OpenConnect UI/OpenConnect UI.app", Some(false)),
            ("/Users/u/Downloads/OpenConnect UI.app", Some(false)),
            ("/x/target/debug", None),
            ("/a/.app", None),
            ("rel/A.app", None),
            ("/AppTranslocation", None),
        ];
        for (path, want) in rows {
            let got = app_location(Path::new(path));
            let want = match want {
                Some(false) => AppLocation::Plain(PathBuf::from(path)),
                Some(true) => AppLocation::Translocated(PathBuf::from(path)),
                None => AppLocation::NotBundled,
            };
            assert_eq!(got, want, "{path}");
        }
        let tr = MacAppRemover::with(
            None,
            app_location(Path::new("/p/AppTranslocation/U/d/X.app")),
        );
        assert_eq!(tr.trash_app(), Err(TrashError::Translocated));
        let nb = MacAppRemover::with(None, AppLocation::NotBundled);
        assert_eq!(nb.trash_app(), Err(TrashError::NotBundled));
    }
}
