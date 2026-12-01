//! The install step (task 031): `helper --install-openconnect <absolute dir>` copies the bundled
//! openconnect tree (`<app>/Contents/Helpers/openconnect`, or `target/release/openconnect-bundle`)
//! into the root-owned copy `/Library/PrivilegedHelperTools/<bundle id>/openconnect/` and writes
//! its `manifest.sha256`.
//!
//! The source is writable by the user, and root reads it, so it is read only through file
//! descriptors: the source root and `bin/`, `etc/`, `lib/` open with
//! `O_DIRECTORY | O_NOFOLLOW`, each file with `O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC`,
//! and `fstat` on that descriptor decides. Passes only (closed list): the source root holds
//! exactly `bin`, `etc`, `lib`; `bin/` exactly `openconnect`; `etc/` exactly `gnutls-config`
//! (task 031.02), `vpnc-script` and `vpnc-wrapper`; `lib/` 0 to 253 names of the manifest's `LibName` grammar; each file regular,
//! one link, readable by everyone (`mode & 0o444 == 0o444`: only bytes any user could read are
//! copied), at most 64 MiB. Anything else → exit 1 with the destination unchanged.
//!
//! The bytes are read from those descriptors into new files (`O_CREAT | O_EXCL | O_NOFOLLOW`,
//! 0600) in a fresh stage directory `<bundle id>/openconnect.new` (0700), hashed while written;
//! no extended attribute, file flag or ACL is carried (new files; inherited ACL entries cleared).
//! Owner (root:wheel, or the test owner) and modes (0755 `bin/openconnect`, the two `etc/`
//! scripts and every directory, 0644 `etc/gnutls-config`, `lib/` files and the manifest) are set last; the stage must then pass the
//! Helper's own copy check before it replaces the copy.
//!
//! Destination states (closed list, read with `fstatat(AT_SYMLINK_NOFOLLOW)` before any write):
//! `<bundle id>/` missing → created 0755 with the owner, ACL cleared; `<bundle id>/` a symlink or
//! not a directory → exit 1; `openconnect` a symlink or not a directory → exit 1; a leftover
//! `openconnect.new` or `openconnect.old` → removed first; `openconnect` absent → the stage is
//! renamed to it; `openconnect` a directory → renamed to `openconnect.old`, the stage renamed in,
//! `openconnect.old` removed. A check running between the two renames finds no copy and refuses
//! (task 031 Known limit 6).

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use nix::errno::Errno;
use nix::fcntl::{AtFlags, OFlag, open, openat, renameat};
use nix::sys::stat::{FileStat, Mode, SFlag, fchmod, fstat, fstatat, mkdirat};
use ocui_core::openconnect::copy::{
    CopyPath, DATA_MODE, DIR_MODE, Expect, LibName, MANIFEST_NAME, MAX_COPY_FILE, MAX_LIBS,
    Manifest, ManifestEntry,
};
use sha2::{Digest, Sha256};

use super::copy_check::{CopyLayout, RealFs, check_copy};

/// Why the install refused or failed (closed list). `Display` names the reason and, for a source
/// entry, its name in the bundle tree (never file contents).
#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    /// The source root or one of its directories could not be opened as a directory.
    #[error("source directory {0} refused")]
    SourceDir(String),
    /// The source holds an entry outside the closed layout, or misses one.
    #[error("source layout refused: {0}")]
    SourceLayout(String),
    /// A source file is not a regular, single-link, world-readable file of at most 64 MiB.
    #[error("source file {0} refused")]
    SourceFile(String),
    /// The destination's `<bundle id>/` or `openconnect` is a symlink or not a directory, or its
    /// parent could not be opened.
    #[error("destination refused: {0}")]
    Destination(&'static str),
    /// The written stage failed the Helper's copy check.
    #[error("the written copy failed the copy check: {0}")]
    Check(&'static str),
    /// A filesystem call failed.
    #[error("{0}: {1}")]
    Io(&'static str, io::Error),
}

const DIR_FLAGS: OFlag = OFlag::O_RDONLY
    .union(OFlag::O_DIRECTORY)
    .union(OFlag::O_NOFOLLOW)
    .union(OFlag::O_CLOEXEC);
const SRC_FILE_FLAGS: OFlag = OFlag::O_RDONLY
    .union(OFlag::O_NOFOLLOW)
    .union(OFlag::O_NONBLOCK)
    .union(OFlag::O_CLOEXEC);
const NEW_FILE_FLAGS: OFlag = OFlag::O_WRONLY
    .union(OFlag::O_CREAT)
    .union(OFlag::O_EXCL)
    .union(OFlag::O_NOFOLLOW)
    .union(OFlag::O_CLOEXEC);

const STAGE: &str = "openconnect.new";
const OLD: &str = "openconnect.old";
const LIVE: &str = "openconnect";

fn io_err(what: &'static str) -> impl Fn(Errno) -> InstallError {
    move |e| InstallError::Io(what, io::Error::from(e))
}

fn is_dir(st: &FileStat) -> bool {
    SFlag::from_bits_truncate(st.st_mode) & SFlag::S_IFMT == SFlag::S_IFDIR
}

fn is_reg(st: &FileStat) -> bool {
    SFlag::from_bits_truncate(st.st_mode) & SFlag::S_IFMT == SFlag::S_IFREG
}

/// The names in a directory fd (without `.` and `..`).
fn list(fd: &OwnedFd) -> Result<Vec<OsString>, InstallError> {
    let mut d = nix::dir::Dir::openat(fd, ".", DIR_FLAGS, Mode::empty())
        .map_err(io_err("list a directory"))?;
    let mut out = Vec::new();
    for entry in d.iter() {
        let entry = entry.map_err(io_err("list a directory"))?;
        let name = entry.file_name().to_bytes();
        if name != b"." && name != b".." {
            out.push(OsStr::from_bytes(name).to_os_string());
        }
    }
    out.sort();
    Ok(out)
}

/// The source's files, in manifest order: (path, open source file, size).
struct Source {
    files: Vec<(CopyPath, File, u64)>,
}

fn open_src_dir(parent: &OwnedFd, name: &str) -> Result<OwnedFd, InstallError> {
    let fd = openat(parent, name, DIR_FLAGS, Mode::empty())
        .map_err(|_| InstallError::SourceDir(name.to_owned()))?;
    let st = fstat(&fd).map_err(|_| InstallError::SourceDir(name.to_owned()))?;
    if !is_dir(&st) {
        return Err(InstallError::SourceDir(name.to_owned()));
    }
    Ok(fd)
}

fn open_src_file(dir: &OwnedFd, path: &CopyPath) -> Result<(File, u64), InstallError> {
    let refused = || InstallError::SourceFile(path.rel());
    let fd = openat(dir, path.name(), SRC_FILE_FLAGS, Mode::empty()).map_err(|_| refused())?;
    let st = fstat(&fd).map_err(|_| refused())?;
    let size = u64::try_from(st.st_size).map_err(|_| refused())?;
    let readable = u32::from(st.st_mode) & 0o444 == 0o444;
    if !is_reg(&st) || st.st_nlink != 1 || !readable || size > MAX_COPY_FILE {
        return Err(refused());
    }
    Ok((File::from(fd), size))
}

/// Opens and checks the source tree (module docs).
fn read_source(src: &Path) -> Result<Source, InstallError> {
    let root =
        open(src, DIR_FLAGS, Mode::empty()).map_err(|_| InstallError::SourceDir(".".into()))?;
    let st = fstat(&root).map_err(|_| InstallError::SourceDir(".".into()))?;
    if !is_dir(&st) {
        return Err(InstallError::SourceDir(".".into()));
    }
    let want_root: Vec<OsString> = ["bin", "etc", "lib"].iter().map(OsString::from).collect();
    if list(&root)? != want_root {
        return Err(InstallError::SourceLayout(
            "the root holds exactly bin, etc, lib".into(),
        ));
    }
    let bin = open_src_dir(&root, "bin")?;
    let etc = open_src_dir(&root, "etc")?;
    let lib = open_src_dir(&root, "lib")?;
    if list(&bin)? != [OsString::from("openconnect")] {
        return Err(InstallError::SourceLayout(
            "bin holds exactly openconnect".into(),
        ));
    }
    if list(&etc)?
        != [
            OsString::from("gnutls-config"),
            OsString::from("vpnc-script"),
            OsString::from("vpnc-wrapper"),
        ]
    {
        return Err(InstallError::SourceLayout(
            "etc holds exactly gnutls-config, vpnc-script, vpnc-wrapper".into(),
        ));
    }
    let lib_names = list(&lib)?;
    if lib_names.len() > MAX_LIBS {
        return Err(InstallError::SourceLayout(format!(
            "lib holds more than {MAX_LIBS} files"
        )));
    }
    let mut paths = vec![
        (CopyPath::Openconnect, &bin),
        (CopyPath::GnutlsConfig, &etc),
        (CopyPath::VpncScript, &etc),
        (CopyPath::VpncWrapper, &etc),
    ];
    for n in &lib_names {
        let name = n
            .to_str()
            .and_then(|s| LibName::parse(s).ok())
            .ok_or_else(|| {
                InstallError::SourceLayout(format!(
                    "lib/{} is not a dylib name",
                    n.to_string_lossy()
                ))
            })?;
        paths.push((CopyPath::Lib(name), &lib));
    }
    let mut files = Vec::new();
    for (path, dir) in paths {
        let (file, size) = open_src_file(dir, &path)?;
        files.push((path, file, size));
    }
    Ok(Source { files })
}

/// Opens `<root>/Library/PrivilegedHelperTools` and `<bundle id>` under it (created when
/// missing), checking the destination states that refuse before anything is written.
fn open_destination(root: &Path, owner: Expect) -> Result<(OwnedFd, PathBuf), InstallError> {
    let parent_path = root.join("Library").join("PrivilegedHelperTools");
    let parent = open(&parent_path, DIR_FLAGS, Mode::empty())
        .map_err(|_| InstallError::Destination("PrivilegedHelperTools is not a directory"))?;
    let id = ocui_core::BUNDLE_ID;
    let id_path = parent_path.join(id);
    match fstatat(&parent, id, AtFlags::AT_SYMLINK_NOFOLLOW) {
        Ok(st) if is_dir(&st) => {}
        Ok(_) => {
            return Err(InstallError::Destination(
                "<bundle id> is a symlink or not a directory",
            ));
        }
        Err(Errno::ENOENT) => {
            mkdirat(&parent, id, Mode::from_bits_truncate(0o700))
                .map_err(io_err("create <bundle id>"))?;
            let fd = openat(&parent, id, DIR_FLAGS, Mode::empty())
                .map_err(io_err("open <bundle id>"))?;
            set_owner_mode(&fd, owner, DIR_MODE)?;
            clear_acl(&id_path)?;
        }
        Err(e) => return Err(io_err("read <bundle id>")(e)),
    }
    let dir = openat(&parent, id, DIR_FLAGS, Mode::empty())
        .map_err(|_| InstallError::Destination("<bundle id> is a symlink or not a directory"))?;
    Ok((dir, id_path))
}

fn set_owner_mode<Fd: AsFd>(fd: Fd, owner: Expect, mode: u32) -> Result<(), InstallError> {
    std::os::unix::fs::fchown(fd.as_fd(), Some(owner.uid), Some(owner.gid))
        .map_err(|e| InstallError::Io("set the owner", e))?;
    #[allow(
        clippy::cast_possible_truncation,
        reason = "mode is one of the 0o7777 constants"
    )]
    fchmod(fd, Mode::from_bits_truncate(mode as nix::libc::mode_t)).map_err(io_err("set the mode"))
}

/// Removes every ACL entry of `path` itself (a new file's inherited entries).
fn clear_acl(path: &Path) -> Result<(), InstallError> {
    exacl::setfacl(&[path], &[], exacl::AclOption::SYMLINK_ACL)
        .map_err(|e| InstallError::Io("clear an ACL", e))
}

/// Removes `name` under `dir` whatever it is: a directory tree (`remove_dir_all`, which removes
/// a symlink inside it, not its target) or any other entry (`unlinkat`). Absent is fine.
fn remove_entry(dir: &OwnedFd, dir_path: &Path, name: &str) -> Result<(), InstallError> {
    match fstatat(dir, name, AtFlags::AT_SYMLINK_NOFOLLOW) {
        Err(Errno::ENOENT) => Ok(()),
        Err(e) => Err(io_err("read a leftover")(e)),
        Ok(st) if is_dir(&st) => std::fs::remove_dir_all(dir_path.join(name))
            .map_err(|e| InstallError::Io("remove a leftover directory", e)),
        Ok(_) => nix::unistd::unlinkat(dir, name, nix::unistd::UnlinkatFlags::NoRemoveDir)
            .map_err(io_err("remove a leftover")),
    }
}

/// Copies `src` into a new file `name` in `dir`, returning its SHA-256. Reads at most `size + 1`
/// bytes (a source that grew past its `fstat` size, or past 64 MiB, is refused).
fn copy_file(
    dir: &OwnedFd,
    path: &CopyPath,
    src: &mut File,
    size: u64,
    owner: Expect,
    dir_path: &Path,
) -> Result<[u8; 32], InstallError> {
    let fd = openat(
        dir,
        path.name(),
        NEW_FILE_FLAGS,
        Mode::from_bits_truncate(0o600),
    )
    .map_err(io_err("create a file"))?;
    let mut out = File::from(fd);
    clear_acl(&dir_path.join(path.name()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let n = match src.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(InstallError::Io("read a source file", e)),
        };
        total = total.saturating_add(n as u64);
        if total > size || total > MAX_COPY_FILE {
            return Err(InstallError::SourceFile(path.rel()));
        }
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n])
            .map_err(|e| InstallError::Io("write a file", e))?;
    }
    out.sync_all()
        .map_err(|e| InstallError::Io("sync a file", e))?;
    set_owner_mode(&out, owner, path.mode())?;
    Ok(hasher.finalize().into())
}

/// Writes the stage `<bundle id>/openconnect.new` from `source`; returns the file count.
fn write_stage(
    id_dir: &OwnedFd,
    id_path: &Path,
    source: &mut Source,
    owner: Expect,
) -> Result<usize, InstallError> {
    let stage_path = id_path.join(STAGE);
    mkdirat(id_dir, STAGE, Mode::from_bits_truncate(0o700)).map_err(io_err("create the stage"))?;
    let stage =
        openat(id_dir, STAGE, DIR_FLAGS, Mode::empty()).map_err(io_err("open the stage"))?;
    clear_acl(&stage_path)?;
    let mut dirs = Vec::new();
    for d in ["bin", "etc", "lib"] {
        mkdirat(&stage, d, Mode::from_bits_truncate(0o700))
            .map_err(io_err("create a directory"))?;
        let fd = openat(&stage, d, DIR_FLAGS, Mode::empty()).map_err(io_err("open a directory"))?;
        clear_acl(&stage_path.join(d))?;
        dirs.push((d, fd));
    }
    let mut entries = Vec::new();
    for (path, src, size) in &mut source.files {
        let Some((_, dir)) = dirs.iter().find(|(d, _)| *d == path.dir()) else {
            return Err(InstallError::SourceLayout(path.rel()));
        };
        let sha256 = copy_file(dir, path, src, *size, owner, &stage_path.join(path.dir()))?;
        entries.push(ManifestEntry {
            path: path.clone(),
            sha256,
        });
    }
    let count = entries.len();
    let manifest =
        Manifest::new(entries).map_err(|_| InstallError::SourceLayout("manifest".into()))?;
    let fd = openat(
        &stage,
        MANIFEST_NAME,
        NEW_FILE_FLAGS,
        Mode::from_bits_truncate(0o600),
    )
    .map_err(io_err("create the manifest"))?;
    let mut out = File::from(fd);
    clear_acl(&stage_path.join(MANIFEST_NAME))?;
    out.write_all(manifest.render().as_bytes())
        .and_then(|()| out.sync_all())
        .map_err(|e| InstallError::Io("write the manifest", e))?;
    set_owner_mode(&out, owner, DATA_MODE)?;
    for (_, fd) in &dirs {
        set_owner_mode(fd, owner, DIR_MODE)?;
    }
    set_owner_mode(&stage, owner, DIR_MODE)?;
    Ok(count)
}

/// Installs the tree at `src` as the copy under `<root>/Library/PrivilegedHelperTools/<bundle
/// id>/openconnect` with `owner` (root:wheel in production; `root` = `/`). Returns the number of
/// files the manifest lists.
///
/// # Errors
/// An [`InstallError`]; the stage is removed and the copy left as it was (or, when the failure
/// came between the two renames, absent: the next install puts it back).
pub fn install_copy(src: &Path, root: &Path, owner: Expect) -> Result<usize, InstallError> {
    let mut source = read_source(src)?;
    let (id_dir, id_path) = open_destination(root, owner)?;
    let live = match fstatat(&id_dir, LIVE, AtFlags::AT_SYMLINK_NOFOLLOW) {
        Err(Errno::ENOENT) => false,
        Ok(st) if is_dir(&st) => true,
        Ok(_) => {
            return Err(InstallError::Destination(
                "openconnect is a symlink or not a directory",
            ));
        }
        Err(e) => return Err(io_err("read openconnect")(e)),
    };
    remove_entry(&id_dir, &id_path, STAGE)?;
    remove_entry(&id_dir, &id_path, OLD)?;
    let result = write_stage(&id_dir, &id_path, &mut source, owner).and_then(|count| {
        check_copy(&RealFs, &CopyLayout::at(&id_path.join(STAGE)), owner)
            .map_err(|r| InstallError::Check(r.as_str()))?;
        Ok(count)
    });
    let count = match result {
        Ok(n) => n,
        Err(e) => {
            let _ = remove_entry(&id_dir, &id_path, STAGE);
            return Err(e);
        }
    };
    if live {
        renameat(&id_dir, LIVE, &id_dir, OLD).map_err(io_err("move the old copy away"))?;
    }
    renameat(&id_dir, STAGE, &id_dir, LIVE).map_err(io_err("move the new copy in"))?;
    remove_entry(&id_dir, &id_path, OLD)?;
    Ok(count)
}

#[cfg(test)]
#[path = "copy_install_tests.rs"]
mod tests;
