//! Where each binary's log files go, and with which modes.

use std::path::{Path, PathBuf};

use crate::BUNDLE_ID;

/// The per-file byte cap: 10 MiB, the `log file full` line included.
pub const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;
/// How many dated files of one binary remain after a roll (today's included).
pub const KEEP_FILES: usize = 7;
/// The line written once in place of the first line that would take a file past its cap.
pub const FULL_LINE: &str = "log file full\n";
/// Lines queued for the writer thread; past it, new lines are dropped.
pub const LINE_BUFFER: usize = 10_000;

/// Which binary writes the files: the file names start with its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binary {
    /// `agent.log.<date>`.
    Agent,
    /// `helper.log.<date>`.
    Helper,
}

impl Binary {
    /// The file-name prefix before `.log.<date>`.
    #[must_use]
    pub fn prefix(self) -> &'static str {
        match self {
            Binary::Agent => "agent",
            Binary::Helper => "helper",
        }
    }
}

/// A rolling log file set: its directory, file names, modes and cap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileSpec {
    /// The log directory.
    pub dir: PathBuf,
    /// Whose files these are (the name prefix).
    pub binary: Binary,
    /// The directory's mode, set on creation and narrowed to when wider.
    pub dir_mode: u32,
    /// Each file's mode, set on creation and narrowed to when wider.
    pub file_mode: u32,
    /// `(uid, gid)` the directory is given (the Helper's root:wheel); `None` keeps the creator's.
    pub dir_owner: Option<(u32, u32)>,
    /// The per-file byte cap.
    pub cap_bytes: u64,
}

impl FileSpec {
    /// The Agent's files: `<home>/Library/Logs/<bundle id>/agent.log.<date>`, dir `0700`, files
    /// `0600`.
    #[must_use]
    pub fn agent(home: &Path) -> FileSpec {
        FileSpec {
            dir: agent_log_dir(home),
            binary: Binary::Agent,
            dir_mode: 0o700,
            file_mode: 0o600,
            dir_owner: None,
            cap_bytes: MAX_FILE_BYTES,
        }
    }

    /// The Helper's files when it runs as root: `/Library/Logs/<bundle id>/helper.log.<date>`,
    /// dir root:wheel `0755`, files `0644`.
    #[must_use]
    pub fn helper_root() -> FileSpec {
        FileSpec {
            dir: helper_log_dir(),
            binary: Binary::Helper,
            dir_mode: 0o755,
            file_mode: 0o644,
            dir_owner: Some((0, 0)),
            cap_bytes: MAX_FILE_BYTES,
        }
    }
}

/// The Agent's log directory, `<home>/Library/Logs/<bundle id>` (what "View logs" opens).
#[must_use]
pub fn agent_log_dir(home: &Path) -> PathBuf {
    home.join("Library").join("Logs").join(BUNDLE_ID)
}

/// The Helper's log directory when it runs as root, `/Library/Logs/<bundle id>`.
#[must_use]
pub fn helper_log_dir() -> PathBuf {
    Path::new("/Library/Logs").join(BUNDLE_ID)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_log_dir_is_under_library_logs() {
        assert_eq!(
            agent_log_dir(Path::new("/Users/x")),
            PathBuf::from("/Users/x/Library/Logs/dev.ofsazib.openconnect-ui")
        );
        assert_eq!(
            helper_log_dir(),
            PathBuf::from("/Library/Logs/dev.ofsazib.openconnect-ui")
        );
    }

    #[test]
    fn agent_spec() {
        let s = FileSpec::agent(Path::new("/Users/x"));
        assert_eq!(s.dir, agent_log_dir(Path::new("/Users/x")));
        assert_eq!(s.binary.prefix(), "agent");
        assert_eq!((s.dir_mode, s.file_mode, s.dir_owner), (0o700, 0o600, None));
        assert_eq!(s.cap_bytes, 10 * 1024 * 1024);
    }

    #[test]
    fn helper_root_spec() {
        let s = FileSpec::helper_root();
        assert_eq!(
            s.dir,
            PathBuf::from("/Library/Logs/dev.ofsazib.openconnect-ui")
        );
        assert_eq!(s.binary.prefix(), "helper");
        assert_eq!(
            (s.dir_mode, s.file_mode, s.dir_owner),
            (0o755, 0o644, Some((0, 0)))
        );
        assert_eq!(s.cap_bytes, 10 * 1024 * 1024);
        assert_eq!(FULL_LINE.len(), 14);
    }
}
