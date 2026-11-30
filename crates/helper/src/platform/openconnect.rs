//! The pinned openconnect: [`verify`] checks the three pinned files, then runs the binary with
//! `--version`, and returns the [`Verified`] handle — the only way to get one.
//!
//! Checks, in order, before anything runs: for the openconnect copy, then the vpnc-script copy,
//! then the vpnc-wrapper (task 025: openconnect's `--script=`, which runs the vpnc-script),
//! `lstat` and the extended ACL (`acl_get_link_np`, through `exacl`) of the file and of its parent
//! directory, through [`ocui_core::openconnect::check_pinned_path`] (shared with the Agent's SSO
//! sign-in, task 020; regular file, owner
//! root, no group/world write bit, no ACL entry; parent a directory, owner root, no group/world
//! write bit, no ACL entry; an ACL that can't be read counts as one). Then the openconnect copy runs with
//! `--version`: no shell, an empty environment plus `PATH=/usr/bin:/bin`, stdin and stderr null,
//! its own process group, a 5 s deadline; it must exit 0 and print `OpenConnect version v9.N` as
//! its first line (`ocui_core::openconnect::version`). Each refusal logs one `warn` line with the
//! file label and the reason label only.
//!
//! Blocking: the Helper's async code calls it through `tokio::task::spawn_blocking`.

use std::io::{self, Read};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;
use ocui_core::openconnect::{
    MAX_VERSION_OUTPUT, OpenconnectVersion, PinReason, PinnedFile, VERSION_DEADLINE,
    check_pinned_path, parse_version_output, paths,
};

/// How often the `--version` child is polled.
const POLL: Duration = Duration::from_millis(20);

/// A pinned openconnect, vpnc-script and vpnc-wrapper that passed every check of [`verify`]. Its fields are
/// private and [`verify`] is its only constructor, so code that spawns openconnect (task 006)
/// can't name an unchecked path.
///
/// ```compile_fail
/// let v = helper::Verified {
///     openconnect: std::path::PathBuf::from("/tmp/x"),
///     vpnc_script: std::path::PathBuf::from("/tmp/y"),
///     vpnc_wrapper: std::path::PathBuf::from("/tmp/z"),
///     version: ocui_core::openconnect::parse_version_output(b"OpenConnect version v9.21", false)
///         .unwrap(),
/// };
/// ```
#[derive(Debug)]
pub struct Verified {
    openconnect: PathBuf,
    vpnc_script: PathBuf,
    vpnc_wrapper: PathBuf,
    version: OpenconnectVersion,
}

impl Verified {
    /// The checked openconnect copy.
    #[must_use]
    pub fn openconnect(&self) -> &Path {
        &self.openconnect
    }

    /// The checked vpnc-script copy.
    #[must_use]
    pub fn vpnc_script(&self) -> &Path {
        &self.vpnc_script
    }

    /// The checked vpnc-wrapper (task 025).
    #[must_use]
    pub fn vpnc_wrapper(&self) -> &Path {
        &self.vpnc_wrapper
    }

    /// The version the copy printed.
    #[must_use]
    pub const fn version(&self) -> OpenconnectVersion {
        self.version
    }
}

/// Why [`verify`] refused (closed list). `Display` names the file label and the reason only:
/// never a path, file contents or `--version` output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum VerifyError {
    /// A pinned file or its parent failed the pin rule.
    #[error("pinned {file} refused: {reason}")]
    Pin {
        /// Which file.
        file: PinnedFile,
        /// The rule it failed.
        reason: PinReason,
    },
    /// `--version` could not be started.
    #[error("pinned openconnect --version could not start ({0:?})")]
    VersionSpawn(io::ErrorKind),
    /// `--version` (or a process it started holding its output) ran past the 5 s deadline.
    #[error("pinned openconnect --version did not finish within the deadline")]
    VersionTimeout,
    /// `--version` exited non-zero or by a signal.
    #[error("pinned openconnect --version failed")]
    VersionExit,
    /// `--version` printed no `OpenConnect version v9.N` first line.
    #[error("pinned openconnect is not OpenConnect version v9.N")]
    VersionUnsupported,
}

impl VerifyError {
    /// The refused file's label: `openconnect`, `vpnc_script` or `vpnc_wrapper`.
    #[must_use]
    pub const fn file(&self) -> PinnedFile {
        match self {
            Self::Pin { file, .. } => *file,
            _ => PinnedFile::Openconnect,
        }
    }

    /// The reason label (`snake_case`, closed list): a [`PinReason`] label, or `version_spawn`,
    /// `version_timeout`, `version_exit`, `version_unsupported`.
    #[must_use]
    pub const fn reason(&self) -> &'static str {
        match self {
            Self::Pin { reason, .. } => reason.as_str(),
            Self::VersionSpawn(_) => "version_spawn",
            Self::VersionTimeout => "version_timeout",
            Self::VersionExit => "version_exit",
            Self::VersionUnsupported => "version_unsupported",
        }
    }
}

/// The three pinned files.
struct Pins<'a> {
    openconnect: &'a Path,
    vpnc_script: &'a Path,
    vpnc_wrapper: &'a Path,
}

/// Checks the production pinned files (`/Library/PrivilegedHelperTools/<bundle id>.openconnect`
/// `.vpnc-script` and `.vpnc-wrapper`, owner uid 0) and runs `--version` with the 5 s deadline.
///
/// # Errors
///
/// The first refusal, as a [`VerifyError`]; nothing runs after a file check fails.
pub fn verify() -> Result<Verified, VerifyError> {
    let pins = Pins {
        openconnect: Path::new(paths::OPENCONNECT),
        vpnc_script: Path::new(paths::VPNC_SCRIPT),
        vpnc_wrapper: Path::new(paths::VPNC_WRAPPER),
    };
    verify_with(&pins, 0, VERSION_DEADLINE)
}

/// A 60 s `--version` deadline, 20 times the slowest fake spawn seen on a loaded test host
/// (2.9 s), for tests whose result is meant to come from the fake's output and exit, not from
/// the clock. A fake that blocks still ends in `VersionTimeout`. The 5 s deadline has its own
/// tests.
#[cfg(test)]
pub(crate) const NO_LOAD_DEADLINE: Duration = Duration::from_secs(60);

/// [`verify_in`] with [`NO_LOAD_DEADLINE`]. Tests only.
#[cfg(test)]
pub(crate) fn verify_in_unhurried(dir: &Path, owner: u32) -> Result<Verified, VerifyError> {
    verify_in(dir, owner, NO_LOAD_DEADLINE)
}

/// [`verify`] for the three files `<dir>/openconnect`, `<dir>/vpnc-script` and
/// `<dir>/vpnc-wrapper`, with `owner` as the
/// required owner instead of root and `deadline` as the `--version` deadline
/// (`--test-version-deadline-secs`, else [`VERSION_DEADLINE`]). Debug builds and tests only
/// (`--test-openconnect-dir`); a release build has no such function.
#[cfg(any(debug_assertions, test))]
pub(crate) fn verify_in(
    dir: &Path,
    owner: u32,
    deadline: Duration,
) -> Result<Verified, VerifyError> {
    let openconnect = dir.join("openconnect");
    let vpnc_script = dir.join("vpnc-script");
    let vpnc_wrapper = dir.join("vpnc-wrapper");
    let pins = Pins {
        openconnect: &openconnect,
        vpnc_script: &vpnc_script,
        vpnc_wrapper: &vpnc_wrapper,
    };
    verify_with(&pins, owner, deadline)
}

fn verify_with(
    pins: &Pins<'_>,
    root_uid: u32,
    deadline: Duration,
) -> Result<Verified, VerifyError> {
    let result = check_and_run(pins, root_uid, deadline);
    if let Err(e) = &result {
        tracing::warn!(
            event = "openconnect_refused",
            file = e.file().as_str(),
            reason = e.reason()
        );
    }
    result
}

fn check_and_run(
    pins: &Pins<'_>,
    root_uid: u32,
    deadline: Duration,
) -> Result<Verified, VerifyError> {
    check_file(pins.openconnect, PinnedFile::Openconnect, root_uid)?;
    check_file(pins.vpnc_script, PinnedFile::VpncScript, root_uid)?;
    check_file(pins.vpnc_wrapper, PinnedFile::VpncWrapper, root_uid)?;
    let version = run_version(pins.openconnect, deadline)?;
    Ok(Verified {
        openconnect: pins.openconnect.to_path_buf(),
        vpnc_script: pins.vpnc_script.to_path_buf(),
        vpnc_wrapper: pins.vpnc_wrapper.to_path_buf(),
        version,
    })
}

fn check_file(path: &Path, file: PinnedFile, root_uid: u32) -> Result<(), VerifyError> {
    check_pinned_path(path, root_uid, &has_acl).map_err(|reason| VerifyError::Pin { file, reason })
}

/// `false` only when the path's own extended ACL (a symlink's own, never its target's) was read
/// and has no entry; any entry, or any read error, is `true`.
fn has_acl(path: &Path) -> bool {
    !matches!(
        exacl::getfacl(path, exacl::AclOption::SYMLINK_ACL),
        Ok(entries) if entries.is_empty()
    )
}

/// Runs `<path> --version` and applies the version rule; see the module docs.
fn run_version(path: &Path, deadline: Duration) -> Result<OpenconnectVersion, VerifyError> {
    let start = Instant::now();
    let mut child = Command::new(path)
        .arg("--version")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .current_dir("/")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|e| VerifyError::VersionSpawn(e.kind()))?;
    let result = wait_and_read(&mut child, start, deadline);
    // The child is its own group leader (process_group(0)); kill the whole group so no process
    // left in it outlives verify() (one that leaves the group, e.g. by setsid, is not reached).
    // ESRCH (group already gone) is the normal case.
    if let Ok(pgid) = i32::try_from(child.id()) {
        let _ = killpg(Pid::from_raw(pgid), Signal::SIGKILL);
    }
    let _ = child.kill();
    let _ = child.wait();
    result
}

fn wait_and_read(
    child: &mut Child,
    start: Instant,
    deadline: Duration,
) -> Result<OpenconnectVersion, VerifyError> {
    let Some(stdout) = child.stdout.take() else {
        return Err(VerifyError::VersionExit);
    };
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(read_capped(stdout));
    });
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(_) => return Err(VerifyError::VersionExit),
        }
        if start.elapsed() >= deadline {
            return Err(VerifyError::VersionTimeout);
        }
        thread::sleep(POLL);
    };
    let remaining = deadline.saturating_sub(start.elapsed());
    let (head, more) = rx
        .recv_timeout(remaining)
        .map_err(|_| VerifyError::VersionTimeout)?;
    if !status.success() {
        return Err(VerifyError::VersionExit);
    }
    parse_version_output(&head, more).map_err(|_| VerifyError::VersionUnsupported)
}

/// Reads stdout to EOF, keeping the first [`MAX_VERSION_OUTPUT`] bytes; `more` = there was output
/// past them. Reading on (and dropping) the rest keeps a long writer from blocking on a full
/// pipe.
fn read_capped(mut r: ChildStdout) -> (Vec<u8>, bool) {
    let mut head = Vec::with_capacity(MAX_VERSION_OUTPUT);
    let mut more = false;
    let mut buf = [0u8; 8192];
    loop {
        match r.read(&mut buf) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let room = MAX_VERSION_OUTPUT - head.len();
                let take = n.min(room);
                head.extend_from_slice(&buf[..take]);
                more |= n > take;
            }
        }
    }
    (head, more)
}

#[cfg(test)]
#[path = "openconnect_tests.rs"]
mod tests;
