//! The copy check (task 031): before each run of openconnect, the Helper reads the root-owned
//! copy through file descriptors and passes it only when every rule holds. The rules are
//! `ocui_core::openconnect::copy`'s; this module opens, `fstat`s, lists and hashes.
//!
//! Order (the first failure is the refusal):
//! 1. Chain: the anchor (`/` in production) and each directory below it down to the copy root
//!    (`Library`, `PrivilegedHelperTools`, `<bundle id>`, `openconnect`), each opened with
//!    `openat(O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)` relative to the one above:
//!    `check_chain_meta` (a directory, owner uid, no group/world write bit, no ACL entry).
//! 2. Manifest: `openat(O_NOFOLLOW | O_NONBLOCK)` in the copy root, `check_manifest_meta`
//!    (regular, owner uid and gid, 0644, one link, no ACL, at most 64 KiB), read from the fd,
//!    `Manifest::parse`.
//! 3. Directories: the copy root lists only `bin`, `etc`, `lib` and the manifest; `bin/`, `etc/`
//!    and `lib/` open like the chain and pass `check_dir_meta`; each lists only the names the
//!    manifest lists in it.
//! 4. Files: each manifest entry opened `O_NOFOLLOW | O_NONBLOCK` in its directory's fd
//!    (`ELOOP` → `FileSymlink`, `ENOENT` → `FileMissing`), `check_file_meta` (regular, owner uid
//!    and gid, exact mode, one link, no ACL, at most 64 MiB), then the SHA-256 of the fd's bytes
//!    equal to the manifest's.
//!
//! ACLs are read by path (`exacl`, the path's own ACL): `exacl` has no fd call. The path read is
//! the one just opened, and the directory holding it already passed the chain or directory rule
//! (owned by the required uid, no group/world write, no ACL), so only that uid can swap the entry
//! between the open and the ACL read; in production that is root (task 031 Known limit 2).
//!
//! [`check_bounded`] runs one check on its own thread and waits [`COPY_CHECK_DEADLINE`]-style
//! deadlines; at most [`MAX_STALLED_CHECKS`] may be outstanding.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use nix::errno::Errno;
use nix::fcntl::{OFlag, openat};
use nix::sys::stat::{FileStat, Mode, SFlag, fstat};
use ocui_core::openconnect::FileKind;
use ocui_core::openconnect::copy::{
    CopyMeta, CopyPath, CopyReason, Expect, MANIFEST_NAME, MAX_COPY_FILE, MAX_MANIFEST,
    MAX_STALLED_CHECKS, Manifest, ROOT_ENTRIES, check_chain_meta, check_dir_meta, check_file_meta,
    check_listing, check_manifest_meta,
};
use sha2::{Digest, Sha256};

/// The filesystem calls the check makes. [`RealFs`] is the OS; tests use fakes for owners and
/// kinds a non-root test can't create, and for stalls.
pub(crate) trait CopyFs: Send + 'static {
    /// An open directory.
    type Dir;
    /// An open file.
    type File;
    /// Opens the anchor directory (no `O_NOFOLLOW` on the anchor path itself beyond its last
    /// component).
    fn open_anchor(&self, path: &Path) -> io::Result<Self::Dir>;
    /// Opens directory `name` in `dir` without following a symlink.
    fn open_dir_at(&self, dir: &Self::Dir, name: &OsStr) -> io::Result<Self::Dir>;
    /// Opens file `name` in `dir` read-only without following a symlink and without blocking.
    fn open_file_at(&self, dir: &Self::Dir, name: &OsStr) -> io::Result<Self::File>;
    /// `fstat` of the directory plus its ACL answer.
    fn dir_meta(&self, dir: &Self::Dir) -> io::Result<CopyMeta>;
    /// `fstat` of the file plus its ACL answer.
    fn file_meta(&self, file: &Self::File) -> io::Result<CopyMeta>;
    /// The directory's entry names (without `.` and `..`).
    fn list(&self, dir: &Self::Dir) -> io::Result<Vec<OsString>>;
    /// Reads from the file.
    fn read(&self, file: &mut Self::File, buf: &mut [u8]) -> io::Result<usize>;
}

/// Where the copy is: the anchor directory opened first and the chain of directory names from it
/// down to the copy root.
#[derive(Debug, Clone)]
pub(crate) struct CopyLayout {
    anchor: PathBuf,
    chain: Vec<OsString>,
}

impl CopyLayout {
    /// `/` and `Library/PrivilegedHelperTools/<bundle id>/openconnect`.
    pub(crate) fn production() -> Self {
        Self {
            anchor: PathBuf::from("/"),
            chain: ocui_core::openconnect::paths::COPY_CHAIN
                .iter()
                .map(OsString::from)
                .collect(),
        }
    }

    /// A copy root given directly (the install step's stage; `--test-openconnect-dir` in debug
    /// builds): the root is the anchor; the directories above it are not checked.
    pub(crate) fn at(root: &Path) -> Self {
        Self {
            anchor: root.to_path_buf(),
            chain: Vec::new(),
        }
    }

    /// The copy root's path.
    fn root(&self) -> PathBuf {
        let mut p = self.anchor.clone();
        for c in &self.chain {
            p.push(c);
        }
        p
    }

    /// The paths [`check_copy`] returns when the copy passes: `bin/openconnect`,
    /// `etc/vpnc-script` and `etc/vpnc-wrapper` under the copy root. Reads nothing.
    pub(crate) fn paths(&self) -> CopyPaths {
        let root = self.root();
        let at = |p: &CopyPath| root.join(p.rel());
        CopyPaths {
            openconnect: at(&CopyPath::Openconnect),
            vpnc_script: at(&CopyPath::VpncScript),
            vpnc_wrapper: at(&CopyPath::VpncWrapper),
        }
    }
}

/// The paths of a copy that passed the check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CopyPaths {
    /// `bin/openconnect`.
    pub(crate) openconnect: PathBuf,
    /// `etc/vpnc-script`.
    pub(crate) vpnc_script: PathBuf,
    /// `etc/vpnc-wrapper`.
    pub(crate) vpnc_wrapper: PathBuf,
}

/// Why [`check_bounded`] refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CheckError {
    /// The copy failed a rule.
    Copy(CopyReason),
    /// The check did not end within the deadline, or [`MAX_STALLED_CHECKS`] are outstanding.
    Timeout,
}

/// Runs the check (module docs, steps 1–4).
///
/// # Errors
/// The first [`CopyReason`].
pub(crate) fn check_copy<F: CopyFs>(
    fs: &F,
    layout: &CopyLayout,
    expect: Expect,
) -> Result<CopyPaths, CopyReason> {
    // 1. Chain.
    let mut dir = fs
        .open_anchor(&layout.anchor)
        .map_err(|_| CopyReason::ChainOpen)?;
    check_chain_meta(&meta(fs.dir_meta(&dir), CopyReason::ChainOpen)?, expect)?;
    for name in &layout.chain {
        dir = fs
            .open_dir_at(&dir, name)
            .map_err(|_| CopyReason::ChainOpen)?;
        check_chain_meta(&meta(fs.dir_meta(&dir), CopyReason::ChainOpen)?, expect)?;
    }
    let root = dir;
    // 2. Manifest.
    let mut file = fs
        .open_file_at(&root, OsStr::new(MANIFEST_NAME))
        .map_err(|_| CopyReason::ManifestOpen)?;
    check_manifest_meta(
        &meta(fs.file_meta(&file), CopyReason::ManifestOpen)?,
        expect,
    )?;
    let bytes = read_capped(fs, &mut file, MAX_MANIFEST as u64).map_err(|e| match e {
        ReadFail::Io => CopyReason::ManifestRead,
        ReadFail::TooLarge => CopyReason::ManifestSize,
    })?;
    let manifest = Manifest::parse(&bytes).map_err(|_| CopyReason::ManifestMalformed)?;
    // 3. Directories.
    let names = fs.list(&root).map_err(|_| CopyReason::DirList)?;
    check_listing(&bytes_of(&names), &ROOT_ENTRIES)?;
    let mut dirs = Vec::new();
    for d in ["bin", "etc", "lib"] {
        let handle = fs
            .open_dir_at(&root, OsStr::new(d))
            .map_err(|_| CopyReason::DirOpen)?;
        check_dir_meta(&meta(fs.dir_meta(&handle), CopyReason::DirOpen)?, expect)?;
        let names = fs.list(&handle).map_err(|_| CopyReason::DirList)?;
        check_listing(&bytes_of(&names), &manifest.names_in(d))?;
        dirs.push((d, handle));
    }
    // 4. Files.
    for entry in manifest.entries() {
        let Some((_, dir)) = dirs.iter().find(|(d, _)| *d == entry.path.dir()) else {
            return Err(CopyReason::DirOpen);
        };
        check_file(fs, dir, &entry.path, &entry.sha256, expect)?;
    }
    Ok(layout.paths())
}

fn meta(r: io::Result<CopyMeta>, on_err: CopyReason) -> Result<CopyMeta, CopyReason> {
    r.map_err(|_| on_err)
}

fn bytes_of(names: &[OsString]) -> Vec<&[u8]> {
    names.iter().map(|n| n.as_bytes()).collect()
}

fn check_file<F: CopyFs>(
    fs: &F,
    dir: &F::Dir,
    path: &CopyPath,
    want: &[u8; 32],
    expect: Expect,
) -> Result<(), CopyReason> {
    let mut file = fs.open_file_at(dir, OsStr::new(path.name())).map_err(|e| {
        match e.raw_os_error().map(Errno::from_raw) {
            Some(Errno::ELOOP) => CopyReason::FileSymlink,
            Some(Errno::ENOENT) => CopyReason::FileMissing,
            _ => CopyReason::FileOpen,
        }
    })?;
    check_file_meta(
        &meta(fs.file_meta(&file), CopyReason::FileOpen)?,
        path,
        expect,
    )?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let n = match fs.read(&mut file, &mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(CopyReason::FileRead),
        };
        total = total.saturating_add(n as u64);
        if total > MAX_COPY_FILE {
            return Err(CopyReason::FileSize);
        }
        hasher.update(&buf[..n]);
    }
    if hasher.finalize().as_slice() == want.as_slice() {
        Ok(())
    } else {
        Err(CopyReason::HashMismatch)
    }
}

enum ReadFail {
    Io,
    TooLarge,
}

/// Reads to EOF, refusing past `cap` bytes.
fn read_capped<F: CopyFs>(fs: &F, file: &mut F::File, cap: u64) -> Result<Vec<u8>, ReadFail> {
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        match fs.read(file, &mut buf) {
            Ok(0) => return Ok(out),
            Ok(n) => {
                out.extend_from_slice(&buf[..n]);
                if out.len() as u64 > cap {
                    return Err(ReadFail::TooLarge);
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return Err(ReadFail::Io),
        }
    }
}

/// The production counter of outstanding checks.
pub(crate) static STALLED: AtomicUsize = AtomicUsize::new(0);

/// Releases one slot of the counter when the worker ends (normally or by unwinding).
struct Slot(&'static AtomicUsize);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Runs [`check_copy`] on its own thread and waits at most `deadline` for it. Before spawning,
/// it takes one of [`MAX_STALLED_CHECKS`] slots in `slots`; with none free it returns
/// [`CheckError::Timeout`] without touching the filesystem. A worker past the deadline keeps
/// running (a blocked read can't be cancelled) and keeps its slot until it ends.
///
/// # Errors
/// [`CheckError::Copy`] for a failed rule, [`CheckError::Timeout`] past the deadline or with no
/// free slot.
pub(crate) fn check_bounded<F: CopyFs>(
    fs: F,
    layout: CopyLayout,
    expect: Expect,
    deadline: Duration,
    slots: &'static AtomicUsize,
) -> Result<CopyPaths, CheckError> {
    if slots
        .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
            (n < MAX_STALLED_CHECKS).then_some(n + 1)
        })
        .is_err()
    {
        return Err(CheckError::Timeout);
    }
    let slot = Slot(slots);
    let (tx, rx) = mpsc::channel();
    let spawned = thread::Builder::new()
        .name("copy-check".into())
        .spawn(move || {
            let _slot = slot;
            let _ = tx.send(check_copy(&fs, &layout, expect));
        });
    if spawned.is_err() {
        // The closure (and its slot) was dropped with the failed spawn.
        return Err(CheckError::Timeout);
    }
    match rx.recv_timeout(deadline) {
        Ok(r) => r.map_err(CheckError::Copy),
        Err(_) => Err(CheckError::Timeout),
    }
}

/// The OS: `nix` `openat` / `fstat`, `nix::dir::Dir` listings, `exacl` ACL reads by path.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RealFs;

/// An open directory and the path it was opened at (for the ACL read).
#[derive(Debug)]
pub(crate) struct RealDir {
    fd: OwnedFd,
    path: PathBuf,
}

/// An open file and the path it was opened at.
#[derive(Debug)]
pub(crate) struct RealFile {
    file: File,
    path: PathBuf,
}

const DIR_FLAGS: OFlag = OFlag::O_RDONLY
    .union(OFlag::O_DIRECTORY)
    .union(OFlag::O_NOFOLLOW)
    .union(OFlag::O_CLOEXEC);
const FILE_FLAGS: OFlag = OFlag::O_RDONLY
    .union(OFlag::O_NOFOLLOW)
    .union(OFlag::O_NONBLOCK)
    .union(OFlag::O_CLOEXEC);

fn kind_of(st: &FileStat) -> FileKind {
    let fmt = SFlag::from_bits_truncate(st.st_mode) & SFlag::S_IFMT;
    if fmt == SFlag::S_IFREG {
        FileKind::Regular
    } else if fmt == SFlag::S_IFDIR {
        FileKind::Directory
    } else if fmt == SFlag::S_IFLNK {
        FileKind::Symlink
    } else {
        FileKind::Other
    }
}

/// `false` only when the path's own ACL was read and has no entry.
pub(crate) fn has_acl(path: &Path) -> bool {
    !matches!(
        exacl::getfacl(path, exacl::AclOption::SYMLINK_ACL),
        Ok(entries) if entries.is_empty()
    )
}

fn copy_meta<Fd: AsFd>(fd: Fd, path: &Path) -> io::Result<CopyMeta> {
    let st = fstat(fd).map_err(io::Error::from)?;
    Ok(CopyMeta {
        kind: kind_of(&st),
        uid: st.st_uid,
        gid: st.st_gid,
        mode: u32::from(st.st_mode),
        nlink: u64::from(st.st_nlink),
        size: u64::try_from(st.st_size).unwrap_or(u64::MAX),
        acl: has_acl(path),
    })
}

impl CopyFs for RealFs {
    type Dir = RealDir;
    type File = RealFile;

    fn open_anchor(&self, path: &Path) -> io::Result<RealDir> {
        let fd = nix::fcntl::open(path, DIR_FLAGS, Mode::empty()).map_err(io::Error::from)?;
        Ok(RealDir {
            fd,
            path: path.to_path_buf(),
        })
    }

    fn open_dir_at(&self, dir: &RealDir, name: &OsStr) -> io::Result<RealDir> {
        let fd = openat(&dir.fd, name, DIR_FLAGS, Mode::empty()).map_err(io::Error::from)?;
        Ok(RealDir {
            fd,
            path: dir.path.join(name),
        })
    }

    fn open_file_at(&self, dir: &RealDir, name: &OsStr) -> io::Result<RealFile> {
        let fd = openat(&dir.fd, name, FILE_FLAGS, Mode::empty()).map_err(io::Error::from)?;
        Ok(RealFile {
            file: File::from(fd),
            path: dir.path.join(name),
        })
    }

    fn dir_meta(&self, dir: &RealDir) -> io::Result<CopyMeta> {
        copy_meta(&dir.fd, &dir.path)
    }

    fn file_meta(&self, file: &RealFile) -> io::Result<CopyMeta> {
        copy_meta(&file.file, &file.path)
    }

    fn list(&self, dir: &RealDir) -> io::Result<Vec<OsString>> {
        let mut d = nix::dir::Dir::openat(&dir.fd, ".", DIR_FLAGS, Mode::empty())
            .map_err(io::Error::from)?;
        let mut out = Vec::new();
        for entry in d.iter() {
            let entry = entry.map_err(io::Error::from)?;
            let name = entry.file_name().to_bytes();
            if name != b"." && name != b".." {
                out.push(OsStr::from_bytes(name).to_os_string());
            }
        }
        Ok(out)
    }

    fn read(&self, file: &mut RealFile, buf: &mut [u8]) -> io::Result<usize> {
        file.file.read(buf)
    }
}

#[cfg(test)]
#[path = "copy_check_tests.rs"]
mod tests;
