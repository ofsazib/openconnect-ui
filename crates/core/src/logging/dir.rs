//! The log directory check: logging writes only into a real directory (not a symlink, file,
//! socket, fifo or device) at the expected path, with the spec's mode and owner.

use std::fs::{self, DirBuilder, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};

use super::spec::FileSpec;

/// Why logging falls back to stderr instead of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirProblem {
    /// The Agent has no usable home directory (`HOME` unset, empty or relative).
    NoHome,
    /// The log directory path is a symlink (not followed).
    Symlink,
    /// The log directory path exists and is not a directory (a file, socket, fifo or device).
    NotADirectory,
    /// Creating or fixing the directory failed with this I/O error kind.
    Io(io::ErrorKind),
}

/// Makes `spec.dir` a usable log directory: created with `dir_mode` when missing (parents
/// included), set to exactly `dir_mode` when it has another mode, and given `dir_owner` when one
/// is set. The last path component is read with `lstat`: only a real directory passes.
///
/// # Errors
/// [`DirProblem::Symlink`], [`DirProblem::NotADirectory`], or [`DirProblem::Io`] when a step fails.
pub fn prepare_dir(spec: &FileSpec) -> Result<(), DirProblem> {
    let io_err = |e: io::Error| DirProblem::Io(e.kind());
    match fs::symlink_metadata(&spec.dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            DirBuilder::new()
                .recursive(true)
                .mode(spec.dir_mode)
                .create(&spec.dir)
                .map_err(io_err)?;
            // Re-check: the path may have been replaced between the lstat and the mkdir.
            let meta = fs::symlink_metadata(&spec.dir).map_err(io_err)?;
            if !meta.file_type().is_dir() {
                return Err(classify(&meta));
            }
            fix_mode_and_owner(spec, &meta).map_err(io_err)
        }
        Err(e) => Err(io_err(e)),
        Ok(meta) if meta.file_type().is_dir() => fix_mode_and_owner(spec, &meta).map_err(io_err),
        Ok(meta) => Err(classify(&meta)),
    }
}

fn classify(meta: &fs::Metadata) -> DirProblem {
    if meta.file_type().is_symlink() {
        DirProblem::Symlink
    } else {
        DirProblem::NotADirectory
    }
}

fn fix_mode_and_owner(spec: &FileSpec, meta: &fs::Metadata) -> io::Result<()> {
    if meta.mode() & 0o7777 != spec.dir_mode {
        fs::set_permissions(&spec.dir, Permissions::from_mode(spec.dir_mode))?;
    }
    if let Some((uid, gid)) = spec.dir_owner
        && (meta.uid() != uid || meta.gid() != gid)
    {
        std::os::unix::fs::lchown(&spec.dir, Some(uid), Some(gid))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logging::spec::{Binary, MAX_FILE_BYTES};
    use std::path::Path;

    fn spec(dir: &Path, dir_mode: u32) -> FileSpec {
        FileSpec {
            dir: dir.to_path_buf(),
            binary: Binary::Agent,
            dir_mode,
            file_mode: 0o600,
            dir_owner: None,
            cap_bytes: MAX_FILE_BYTES,
        }
    }

    fn mode(p: &Path) -> u32 {
        fs::symlink_metadata(p).unwrap().mode() & 0o7777
    }

    #[test]
    fn missing_dir_is_created_with_its_mode() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("a/b/logs");
        prepare_dir(&spec(&dir, 0o700)).unwrap();
        assert_eq!(mode(&dir), 0o700);
    }

    #[test]
    fn existing_dir_with_wider_mode_is_narrowed() {
        let tmp = tempfile::tempdir().unwrap();
        for (start, want) in [(0o755, 0o700), (0o777, 0o755)] {
            let dir = tmp.path().join(format!("d{start:o}"));
            fs::create_dir(&dir).unwrap();
            fs::set_permissions(&dir, Permissions::from_mode(start)).unwrap();
            prepare_dir(&spec(&dir, want)).unwrap();
            assert_eq!(mode(&dir), want, "{start:o}");
        }
    }

    #[test]
    fn non_directories_are_refused_and_left_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("target");
        fs::create_dir(&target).unwrap();
        fs::set_permissions(&target, Permissions::from_mode(0o755)).unwrap();
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert_eq!(prepare_dir(&spec(&link, 0o700)), Err(DirProblem::Symlink));
        assert_eq!(mode(&target), 0o755, "symlink target must not be touched");

        let file = tmp.path().join("file");
        fs::write(&file, b"x").unwrap();
        assert_eq!(
            prepare_dir(&spec(&file, 0o700)),
            Err(DirProblem::NotADirectory)
        );
        assert_eq!(fs::read(&file).unwrap(), b"x");

        let sock = tmp.path().join("s.sock");
        let _l = std::os::unix::net::UnixListener::bind(&sock).unwrap();
        assert_eq!(
            prepare_dir(&spec(&sock, 0o700)),
            Err(DirProblem::NotADirectory)
        );

        let dangling = tmp.path().join("dangling");
        std::os::unix::fs::symlink(tmp.path().join("nope"), &dangling).unwrap();
        assert_eq!(
            prepare_dir(&spec(&dangling, 0o700)),
            Err(DirProblem::Symlink)
        );
        assert!(!tmp.path().join("nope").exists());
    }

    #[test]
    fn parent_that_is_a_file_gives_an_io_problem() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("file");
        fs::write(&file, b"x").unwrap();
        assert!(matches!(
            prepare_dir(&spec(&file.join("logs"), 0o700)),
            Err(DirProblem::Io(_))
        ));
    }
}
