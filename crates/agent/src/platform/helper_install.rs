//! The Helper install port's macOS adapter (task 029, [`ocui_core::helper_setup::HelperInstaller`]).
//!
//! `locate` finds the bundled script of the running app: the main bundle's path
//! (`NSBundle.mainBundle.bundlePath`) must name a directory whose name ends in `.app` (else
//! `NotBundled`); the app
//! and `<app>/Contents/Resources/helper/<install.sh | uninstall.sh>` are resolved with
//! `realpath` (`fs::canonicalize`; a script that can't be resolved is `OutsideBundle`) and
//! checked by [`CheckedScript::new`] (the resolved script must be exactly that path inside the
//! resolved app, so a symlink out of the bundle is refused); the script must then be a regular
//! file (`NotRegularFile`). `uid` is `getuid()` as an [`AllowedUid`]. The main bundle is the
//! app the running Agent was started from: a process running as the user that starts an Agent
//! from another app gets that app's script offered to the administrator prompt (task 029 Known
//! limit 11; the same trust as Known limit 1, a user-writable bundle).
//!
//! `run` starts only `/usr/bin/osascript`, after `check_pinned_path` (root-owned, not writable by
//! group or others, no ACL, in a root-owned parent of the same kind; else
//! `OsascriptUnpinned`), with the argv's two other elements, an environment of only
//! `PATH=/usr/bin:/bin:/usr/sbin:/sbin`, stdin and stdout null and stderr read (only its last
//! [`MAX_STDERR`] bytes are kept), then maps the exit with [`map_outcome`]. No stderr text is
//! logged or returned. It blocks until the user answers the prompt and the script ends: the
//! caller runs it on the blocking pool.

use std::collections::VecDeque;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use ocui_core::helper_setup::{
    AdminArgv, AllowedUid, CheckedScript, HelperInstaller, InstallOutcome, MAX_STDERR, OSASCRIPT,
    Refusal, ScriptKind, map_outcome,
};
use ocui_core::openconnect::check_pinned_path;

/// The environment `osascript` runs with: this one variable.
pub const OSASCRIPT_PATH_VAR: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

/// The macOS installer.
#[derive(Debug, Clone)]
pub struct MacHelperInstaller {
    /// The app used; `None`: the running process's main bundle.
    bundle: Option<PathBuf>,
    /// The program run in place of argv[0] (`/usr/bin/osascript` outside tests).
    program: PathBuf,
    /// The owner the pin check requires (root outside tests).
    owner: u32,
}

impl MacHelperInstaller {
    /// The installer of the running app, running `/usr/bin/osascript`.
    #[must_use]
    pub fn production() -> Self {
        Self {
            bundle: None,
            program: PathBuf::from(OSASCRIPT),
            owner: 0,
        }
    }

    /// Tests only: `bundle` as the running app, `program` in place of `/usr/bin/osascript`,
    /// `owner` as the pin check's required owner.
    #[cfg(test)]
    pub(crate) fn with(bundle: PathBuf, program: PathBuf, owner: u32) -> Self {
        Self {
            bundle: Some(bundle),
            program,
            owner,
        }
    }
}

/// `false` only when the path's own extended ACL (a symlink's own) was read and has no entry.
fn has_acl(path: &Path) -> bool {
    !matches!(
        exacl::getfacl(path, exacl::AclOption::SYMLINK_ACL),
        Ok(entries) if entries.is_empty()
    )
}

/// `bundle` when it is an absolute path whose last component is `<name>.app`.
fn app_root(bundle: &Path) -> Result<PathBuf, Refusal> {
    let is_app = bundle.is_absolute()
        && bundle.file_name().is_some_and(|f| {
            let f = Path::new(f);
            f.extension().is_some_and(|e| e == "app")
                && f.file_stem().is_some_and(|s| !s.is_empty())
        });
    if is_app {
        Ok(bundle.to_path_buf())
    } else {
        Err(Refusal::NotBundled)
    }
}

/// The running process's main bundle path.
fn main_bundle() -> PathBuf {
    PathBuf::from(
        objc2_foundation::NSBundle::mainBundle()
            .bundlePath()
            .to_string(),
    )
}

/// Reads `r` to its end, keeping only the last [`MAX_STDERR`] bytes.
fn read_tail(mut r: impl Read) -> Vec<u8> {
    let mut tail: VecDeque<u8> = VecDeque::with_capacity(MAX_STDERR);
    let mut buf = [0u8; 8192];
    loop {
        match r.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                tail.extend(&buf[..n]);
                let over = tail.len().saturating_sub(MAX_STDERR);
                tail.drain(..over);
            }
        }
    }
    tail.into()
}

impl HelperInstaller for MacHelperInstaller {
    fn locate(&self, kind: ScriptKind) -> Result<CheckedScript, Refusal> {
        let bundle = self.bundle.clone().unwrap_or_else(main_bundle);
        let root = app_root(&bundle)?;
        let bundle_real = fs::canonicalize(&root).map_err(|_| Refusal::NotBundled)?;
        let script = root
            .join("Contents/Resources/helper")
            .join(kind.file_name());
        let script_real = fs::canonicalize(&script).map_err(|_| Refusal::OutsideBundle)?;
        let checked = CheckedScript::new(kind, &bundle_real, &script_real)?;
        match fs::symlink_metadata(&script_real) {
            Ok(m) if m.file_type().is_file() => Ok(checked),
            _ => Err(Refusal::NotRegularFile),
        }
    }

    fn uid(&self) -> Option<AllowedUid> {
        AllowedUid::new(nix::unistd::getuid().as_raw())
    }

    fn run(&self, argv: &AdminArgv) -> InstallOutcome {
        if check_pinned_path(&self.program, self.owner, &has_acl).is_err() {
            return InstallOutcome::Refused(Refusal::OsascriptUnpinned);
        }
        let [_, e, text] = argv.as_slice();
        let child = Command::new(&self.program)
            .arg(e)
            .arg(text)
            .env_clear()
            .env("PATH", OSASCRIPT_PATH_VAR)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn();
        let Ok(mut child) = child else {
            return InstallOutcome::Refused(Refusal::Spawn);
        };
        let stderr = child.stderr.take().map_or_default(read_tail);
        match child.wait() {
            Ok(status) => map_outcome(status.code(), &stderr),
            Err(_) => map_outcome(None, &stderr),
        }
    }
}

#[cfg(test)]
#[path = "helper_install_tests.rs"]
mod tests;
