//! The openconnect copy: [`verify`] runs the copy check (task 031, `platform::copy_check`), then
//! runs the copy's binary with `--version`, and returns the [`Verified`] handle — the only way
//! to get one.
//!
//! First the copy check, bounded at 5 s (`CopyCheckTimeout` past it, or when 4 earlier checks
//! are still stalled): every directory from `/` down to
//! `/Library/PrivilegedHelperTools/<bundle id>/openconnect` root-owned without group/world write
//! or ACL entry; the manifest root:wheel 0644, one link, no ACL, well-formed; each listed file
//! regular, root:wheel, its exact mode, one link, no ACL, its SHA-256 equal to the manifest; no
//! entry the layout and manifest do not list. Then the copy's `bin/openconnect` runs with
//! `--version`: no shell, an empty environment plus `PATH=/usr/bin:/bin`, stdin and stderr null,
//! its own process group, a 5 s deadline of its own; it must exit 0 and print
//! `OpenConnect version v9.N` as its first line (`ocui_core::openconnect::version`). Each
//! refusal logs one `warn` line with the area label and the reason label only.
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
use ocui_core::openconnect::copy::{COPY_CHECK_DEADLINE, CopyReason, Expect};
use ocui_core::openconnect::{
    MAX_VERSION_OUTPUT, OpenconnectVersion, VERSION_DEADLINE, parse_version_output,
};

use super::copy_check::{CheckError, CopyLayout, CopyPaths, RealFs, STALLED, check_bounded};

/// How often the `--version` child is polled.
const POLL: Duration = Duration::from_millis(20);

/// An openconnect copy that passed every check of [`verify`]. Its fields are private and
/// [`verify`] is its only constructor, so code that spawns openconnect (task 006) can't name an
/// unchecked path.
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
    /// The checked copy's `bin/openconnect`.
    #[must_use]
    pub fn openconnect(&self) -> &Path {
        &self.openconnect
    }

    /// The checked copy's `etc/vpnc-script`.
    #[must_use]
    pub fn vpnc_script(&self) -> &Path {
        &self.vpnc_script
    }

    /// The checked copy's `etc/vpnc-wrapper` (task 025).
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

/// Why [`verify`] refused (closed list). `Display` names the area and reason labels only: never
/// a path, a file name, file contents or `--version` output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum VerifyError {
    /// The copy failed the copy check (task 031).
    #[error("openconnect copy refused: {} {}", .0.area().as_str(), .0.as_str())]
    Copy(CopyReason),
    /// The copy check ran past its 5 s deadline, or 4 earlier checks are still stalled.
    #[error("openconnect copy check did not finish within the deadline")]
    CopyTimeout,
    /// `--version` could not be started.
    #[error("openconnect --version could not start ({0:?})")]
    VersionSpawn(io::ErrorKind),
    /// `--version` (or a process it started holding its output) ran past the 5 s deadline.
    #[error("openconnect --version did not finish within the deadline")]
    VersionTimeout,
    /// `--version` exited non-zero or by a signal.
    #[error("openconnect --version failed")]
    VersionExit,
    /// `--version` printed no `OpenConnect version v9.N` first line.
    #[error("openconnect is not OpenConnect version v9.N")]
    VersionUnsupported,
}

impl VerifyError {
    /// The area label: a `CopyArea` label (`chain`, `manifest`, `dir`, `file`), `copy` for
    /// [`VerifyError::CopyTimeout`], `version` for the `--version` refusals.
    #[must_use]
    pub const fn area(&self) -> &'static str {
        match self {
            Self::Copy(reason) => reason.area().as_str(),
            Self::CopyTimeout => "copy",
            Self::VersionSpawn(_)
            | Self::VersionTimeout
            | Self::VersionExit
            | Self::VersionUnsupported => "version",
        }
    }

    /// The reason label (`snake_case`, closed list): a `CopyReason` label, or
    /// `copy_check_timeout`, `version_spawn`, `version_timeout`, `version_exit`,
    /// `version_unsupported`.
    #[must_use]
    pub const fn reason(&self) -> &'static str {
        match self {
            Self::Copy(reason) => reason.as_str(),
            Self::CopyTimeout => "copy_check_timeout",
            Self::VersionSpawn(_) => "version_spawn",
            Self::VersionTimeout => "version_timeout",
            Self::VersionExit => "version_exit",
            Self::VersionUnsupported => "version_unsupported",
        }
    }
}

/// Checks the production copy (owner root:wheel) within [`COPY_CHECK_DEADLINE`], then runs
/// `--version` with its own 5 s deadline.
///
/// # Errors
///
/// The first refusal, as a [`VerifyError`]; nothing runs after the copy check fails.
pub fn verify() -> Result<Verified, VerifyError> {
    verify_with(
        || {
            check_bounded(
                RealFs,
                CopyLayout::production(),
                Expect::ROOT,
                COPY_CHECK_DEADLINE,
                &STALLED,
            )
        },
        VERSION_DEADLINE,
    )
}

/// A 60 s `--version` deadline, 20 times the slowest fake spawn seen on a loaded test host
/// (2.9 s), for tests whose result is meant to come from the fake's output and exit, not from
/// the clock. A fake that blocks still ends in `VersionTimeout`. The 5 s deadline has its own
/// tests.
#[cfg(test)]
pub(crate) const NO_LOAD_DEADLINE: Duration = Duration::from_secs(60);

/// The copy-check deadline of [`verify_in_unhurried`]: `ocui_test_support::budget::COPY_CHECK_RUN`
/// (30 s), for tests whose result is meant to come from the copy, not from the clock (task 041).
/// The 5 s [`COPY_CHECK_DEADLINE`] has its own tests (`check_past_deadline_times_out`).
#[cfg(test)]
pub(crate) const NO_LOAD_COPY_CHECK: Duration = ocui_test_support::budget::COPY_CHECK_RUN;

/// [`verify_in`]'s copy check and `--version` run with [`NO_LOAD_COPY_CHECK`] and
/// [`NO_LOAD_DEADLINE`] in place of the 5 s deadlines: for tests whose subject is the copy check.
/// Tests only.
#[cfg(test)]
pub(crate) fn verify_in_unhurried(dir: &Path, owner: u32) -> Result<Verified, VerifyError> {
    let expect = Expect {
        uid: owner,
        gid: nix::unistd::getegid().as_raw(),
    };
    let layout = CopyLayout::at(dir);
    verify_with(
        move || check_bounded(RealFs, layout, expect, NO_LOAD_COPY_CHECK, &STALLED),
        NO_LOAD_DEADLINE,
    )
}

/// The copy root `dir`'s paths ([`CopyLayout::paths`]) with no copy check, then `--version` with
/// [`NO_LOAD_DEADLINE`]: for tests whose subject is not the copy check, so the copy check's
/// files reads and hashing are not on their path (task 041). Tests only: the unit-test target is
/// the only build that compiles it.
#[cfg(test)]
pub(crate) fn verify_in_unchecked(dir: &Path) -> Result<Verified, VerifyError> {
    let layout = CopyLayout::at(dir);
    verify_with(move || Ok(layout.paths()), NO_LOAD_DEADLINE)
}

/// [`verify`] for the copy root `dir` (its directories above are not checked), with `owner` as
/// the required uid and the Helper's egid as the required gid instead of root:wheel, and
/// `deadline` as the `--version` deadline (`--test-version-deadline-secs`, else
/// [`VERSION_DEADLINE`]). Debug builds and tests only (`--test-openconnect-dir`); a release build
/// has no such function.
#[cfg(any(debug_assertions, test))]
pub(crate) fn verify_in(
    dir: &Path,
    owner: u32,
    deadline: Duration,
) -> Result<Verified, VerifyError> {
    let expect = Expect {
        uid: owner,
        gid: nix::unistd::getegid().as_raw(),
    };
    let layout = CopyLayout::at(dir);
    verify_with(
        move || check_bounded(RealFs, layout, expect, COPY_CHECK_DEADLINE, &STALLED),
        deadline,
    )
}

/// Runs `check`, then `--version` with `deadline`; logs a refusal's labels.
pub(crate) fn verify_with(
    check: impl FnOnce() -> Result<CopyPaths, CheckError>,
    deadline: Duration,
) -> Result<Verified, VerifyError> {
    let result = check_and_run(check, deadline);
    if let Err(e) = &result {
        tracing::warn!(
            event = "openconnect_refused",
            area = e.area(),
            reason = e.reason()
        );
    }
    result
}

fn check_and_run(
    check: impl FnOnce() -> Result<CopyPaths, CheckError>,
    deadline: Duration,
) -> Result<Verified, VerifyError> {
    let paths = check().map_err(|e| match e {
        CheckError::Copy(reason) => VerifyError::Copy(reason),
        CheckError::Timeout => VerifyError::CopyTimeout,
    })?;
    let version = run_version(&paths.openconnect, deadline)?;
    Ok(Verified {
        openconnect: paths.openconnect,
        vpnc_script: paths.vpnc_script,
        vpnc_wrapper: paths.vpnc_wrapper,
        version,
    })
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
