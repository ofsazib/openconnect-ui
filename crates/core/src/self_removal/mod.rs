//! The Helper's self-removal (task 029.01): the record `installed-by.toml` ([`decode`],
//! [`encode`]), the copy check ([`copy_found`]), the 24 h decision ([`decide`]) and the fixed
//! deletion targets ([`RemovalPaths`]).
//!
//! OS-neutral parts only. The Helper's `platform` module reads and writes the record (with its
//! owner, mode and link checks) and deletes the targets; its `self_check` module runs the check
//! on a timer.
//!
//! The record has exactly three keys: `app_path` (an [`AppPath`]), `bundle_id` (equal to
//! [`crate::BUNDLE_ID`]) and the optional `missing_since` (seconds since the Unix epoch,
//! `1..=253_402_300_799`). [`decode`] refuses every other shape with its [`Refusal`]. `app_path`
//! is only ever compared and `lstat`ed by the Helper: no target in [`RemovalPaths`] is built
//! from it.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;

use crate::BUNDLE_ID;

/// The record's file name, in `/Library/Application Support/<bundle id>/`.
pub const INSTALLED_BY: &str = "installed-by.toml";

/// Largest record read, in bytes.
pub const MAX_INSTALLED_BY_BYTES: usize = 4096;

/// Longest `app_path`, in bytes.
pub const MAX_APP_PATH: usize = 1024;

/// How long no copy may be found before the Helper removes itself.
pub const WINDOW: Duration = Duration::from_hours(24);

/// Time between two checks.
pub const CHECK_EVERY: Duration = Duration::from_hours(1);

/// Time from the Helper's `ready` to its first check (an Agent started at login connects first).
pub const START_GRACE: Duration = Duration::from_secs(120);

/// Longest one check may take; a later result is dropped.
pub const CHECK_DEADLINE: Duration = Duration::from_secs(10);

/// Largest `missing_since` accepted (9999-12-31T23:59:59Z).
pub const MAX_WALL_SECS: u64 = 253_402_300_799;

/// Seconds since the Unix epoch (wall clock).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WallSecs(pub u64);

/// The installing app's bundle path: absolute, at most [`MAX_APP_PATH`] bytes, every component
/// non-empty and not `.` or `..`, no control character (0x00–0x1f, 0x7f), the last component
/// ending in `.app` after at least one byte. Its `Debug` hides the path (logs carry no path).
#[derive(Clone, PartialEq, Eq)]
pub struct AppPath(String);

impl AppPath {
    /// Parses `text` by the rule in the type docs.
    ///
    /// # Errors
    /// [`Refusal::BadAppPath`] for every text the rule refuses.
    pub fn parse(text: &str) -> Result<Self, Refusal> {
        let ok = text.len() <= MAX_APP_PATH
            && text.starts_with('/')
            && !text.chars().any(|c| c.is_ascii_control())
            && text[1..]
                .split('/')
                .all(|part| !matches!(part, "" | "." | ".."))
            && text
                .rsplit('/')
                .next()
                .and_then(|last| last.strip_suffix(".app"))
                .is_some_and(|stem| !stem.is_empty());
        if ok {
            Ok(Self(text.to_owned()))
        } else {
            Err(Refusal::BadAppPath)
        }
    }

    /// The path.
    #[must_use]
    pub fn as_path(&self) -> &Path {
        Path::new(&self.0)
    }

    /// The path text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for AppPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AppPath(..)")
    }
}

/// What `installed-by.toml` records (its `bundle_id` is checked against [`BUNDLE_ID`] and not
/// kept).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledBy {
    /// The installing app's path.
    pub app_path: AppPath,
    /// When the check first found no copy; `None` while a copy is found.
    pub missing_since: Option<WallSecs>,
}

/// Why the record does not enable the self-check (closed list). Each refusal disables the
/// self-check: no removal, no write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    /// No record.
    #[error("missing")]
    Missing,
    /// Over [`MAX_INSTALLED_BY_BYTES`].
    #[error("oversized")]
    Oversized,
    /// Not UTF-8.
    #[error("not_utf8")]
    NotUtf8,
    /// Not TOML, or `app_path` / `bundle_id` missing or not a string.
    #[error("malformed")]
    Malformed,
    /// A key outside `app_path`, `bundle_id`, `missing_since`.
    #[error("unknown_field")]
    UnknownField,
    /// `bundle_id` is not this build's bundle id.
    #[error("bundle_id_mismatch")]
    BundleIdMismatch,
    /// `app_path` breaks the [`AppPath`] rule.
    #[error("bad_app_path")]
    BadAppPath,
    /// `missing_since` is not an integer in `1..=MAX_WALL_SECS`.
    #[error("bad_missing_since")]
    BadMissingSince,
    /// The record is a symlink.
    #[error("symlink")]
    Symlink,
    /// The record is not a regular file.
    #[error("not_regular")]
    NotRegular,
    /// The record's owner is not the required one (root).
    #[error("not_root_owned")]
    NotRootOwned,
    /// The record's mode is not exactly 0644.
    #[error("bad_mode")]
    BadMode,
    /// The record has more than one hard link.
    #[error("hardlinked")]
    Hardlinked,
    /// Its directory is not a real directory owned by the required owner with no group or
    /// other permission bits.
    #[error("bad_dir")]
    BadDir,
    /// The Helper does not run as root (and has no test root).
    #[error("not_root")]
    NotRoot,
    /// Another I/O error.
    #[error("io")]
    Io,
}

impl Refusal {
    /// The log text (`self_check_disabled reason=<kind>`).
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Oversized => "oversized",
            Self::NotUtf8 => "not_utf8",
            Self::Malformed => "malformed",
            Self::UnknownField => "unknown_field",
            Self::BundleIdMismatch => "bundle_id_mismatch",
            Self::BadAppPath => "bad_app_path",
            Self::BadMissingSince => "bad_missing_since",
            Self::Symlink => "symlink",
            Self::NotRegular => "not_regular",
            Self::NotRootOwned => "not_root_owned",
            Self::BadMode => "bad_mode",
            Self::Hardlinked => "hardlinked",
            Self::BadDir => "bad_dir",
            Self::NotRoot => "not_root",
            Self::Io => "io",
        }
    }
}

const KEYS: [&str; 3] = ["app_path", "bundle_id", "missing_since"];

/// Parses the record's bytes (see the module docs).
///
/// # Errors
/// The [`Refusal`] of the first rule `bytes` breaks: size, UTF-8, TOML, keys, `bundle_id`,
/// `app_path`, `missing_since`.
pub fn decode(bytes: &[u8]) -> Result<InstalledBy, Refusal> {
    if bytes.len() > MAX_INSTALLED_BY_BYTES {
        return Err(Refusal::Oversized);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| Refusal::NotUtf8)?;
    let table: toml::Table = toml::from_str(text).map_err(|_| Refusal::Malformed)?;
    if table.keys().any(|k| !KEYS.contains(&k.as_str())) {
        return Err(Refusal::UnknownField);
    }
    let app_path = table
        .get("app_path")
        .and_then(toml::Value::as_str)
        .ok_or(Refusal::Malformed)?;
    let bundle_id = table
        .get("bundle_id")
        .and_then(toml::Value::as_str)
        .ok_or(Refusal::Malformed)?;
    if bundle_id != BUNDLE_ID {
        return Err(Refusal::BundleIdMismatch);
    }
    let app_path = AppPath::parse(app_path)?;
    let missing_since = match table.get("missing_since") {
        None => None,
        Some(v) => Some(
            v.as_integer()
                .and_then(|n| u64::try_from(n).ok())
                .filter(|n| (1..=MAX_WALL_SECS).contains(n))
                .map(WallSecs)
                .ok_or(Refusal::BadMissingSince)?,
        ),
    };
    Ok(InstalledBy {
        app_path,
        missing_since,
    })
}

#[derive(Serialize)]
struct Raw<'a> {
    app_path: &'a str,
    bundle_id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    missing_since: Option<i64>,
}

/// The record's text for `record` (`bundle_id` = [`BUNDLE_ID`]).
#[must_use]
pub fn encode(record: &InstalledBy) -> String {
    let raw = Raw {
        app_path: record.app_path.as_str(),
        bundle_id: BUNDLE_ID,
        missing_since: record.missing_since.and_then(|w| i64::try_from(w.0).ok()),
    };
    toml::to_string(&raw).unwrap_or_default()
}

/// What one check found (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Found {
    /// A copy of the app exists (a directory at the recorded path, or the app connected).
    Copy,
    /// No copy found.
    NoCopy,
    /// The check did not finish (timed out): no timer change.
    Unknown,
}

/// The copy check's two signals (closed list): `peer_seen` (an accepted `Hello` since the
/// previous check, or a connection still open) or a directory at the recorded path (`is_dir`
/// of it) → [`Found::Copy`]; neither → [`Found::NoCopy`]. Never [`Found::Unknown`].
pub fn copy_found(recorded: &AppPath, is_dir: &dyn Fn(&Path) -> bool, peer_seen: bool) -> Found {
    if peer_seen || is_dir(recorded.as_path()) {
        Found::Copy
    } else {
        Found::NoCopy
    }
}

/// The process's own count of the missing time: the stored `missing_since` it was set for, the
/// monotonic instant it was set at and the wall time credited then; and the wall time of the
/// last found copy whose record write is not confirmed yet (round 2, F1: a stored
/// `missing_since` older than it is superseded, so a failed `Reset` write never lets the old
/// window count).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Timer {
    anchor: Option<Anchor>,
    copy_seen: Option<WallSecs>,
}

impl Timer {
    /// The record write a [`Decision::Reset`] or [`Decision::Start`] asked for succeeded: the
    /// stored value now reflects the last found copy.
    pub const fn record_written(&mut self) {
        self.copy_seen = None;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Anchor {
    since: WallSecs,
    mono: Duration,
    credited: Duration,
}

/// What [`decide`] asks the check to do (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Nothing to write.
    Keep,
    /// A copy was found: write the record without `missing_since`.
    Reset,
    /// No copy, no (usable) `missing_since`: write it as this time.
    Start(WallSecs),
    /// No copy for less than [`WINDOW`]: nothing to write.
    Wait,
    /// No copy for [`WINDOW`] or longer: remove the Helper.
    Remove,
}

/// The 24 h decision. `stored` is the record's `missing_since`, `now_wall` the wall clock,
/// `now_mono` a monotonic clock (on macOS not counting sleep).
///
/// - [`Found::Copy`] → [`Decision::Reset`] when `stored` is set, else [`Decision::Keep`]; the
///   timer is cleared and the copy's wall time kept until [`Timer::record_written`].
/// - [`Found::Unknown`] → [`Decision::Keep`], the timer unchanged.
/// - [`Found::NoCopy`] with no `stored`, with `now_wall` before `stored` (the clock went back),
///   or with `stored` before a copy found since the last confirmed write (a failed `Reset`
///   write) → [`Decision::Start`]`(now_wall)`.
/// - [`Found::NoCopy`] otherwise: the elapsed time is the smaller of `now_wall − stored` and
///   the timer's credited wall time plus the monotonic time since its anchor (a timer first
///   anchored on this `stored` credits `now_wall − stored`, so a restarted Helper resumes);
///   [`Decision::Remove`] at [`WINDOW`] or more, else [`Decision::Wait`].
pub fn decide(
    timer: &mut Timer,
    stored: Option<WallSecs>,
    now_wall: WallSecs,
    now_mono: Duration,
    found: Found,
) -> Decision {
    match found {
        Found::Unknown => Decision::Keep,
        Found::Copy => {
            timer.anchor = None;
            timer.copy_seen = Some(now_wall);
            if stored.is_some() {
                Decision::Reset
            } else {
                Decision::Keep
            }
        }
        Found::NoCopy => {
            let unsuperseded = |w0: &WallSecs| timer.copy_seen.is_none_or(|c| *w0 >= c);
            let Some(since) = stored.filter(|w0| now_wall >= *w0 && unsuperseded(w0)) else {
                timer.anchor = Some(Anchor {
                    since: now_wall,
                    mono: now_mono,
                    credited: Duration::ZERO,
                });
                return Decision::Start(now_wall);
            };
            let wall = Duration::from_secs(now_wall.0 - since.0);
            let anchor = match timer.anchor {
                Some(a) if a.since == since && now_mono >= a.mono => a,
                _ => {
                    let a = Anchor {
                        since,
                        mono: now_mono,
                        credited: wall,
                    };
                    timer.anchor = Some(a);
                    a
                }
            };
            let counted = anchor
                .credited
                .saturating_add(now_mono.saturating_sub(anchor.mono));
            if wall.min(counted) >= WINDOW {
                Decision::Remove
            } else {
                Decision::Wait
            }
        }
    }
}

/// How a target is deleted (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetKind {
    /// A file or symlink is unlinked (a symlink's target untouched); a directory is left in
    /// place.
    File,
    /// A file or symlink is unlinked; a directory is removed with what it holds (symlinks
    /// inside not followed).
    Entry,
    /// Removed only when it is an empty directory; else left in place.
    EmptyDir,
}

/// The Helper's deletion targets (closed list), in removal order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// `Library/Application Support/<id>/killswitch.toml`.
    KillSwitchState,
    /// `Library/Application Support/<id>/killswitch.toml.new`.
    KillSwitchStateNew,
    /// `Library/PrivilegedHelperTools/<id>/openconnect`.
    Copy,
    /// `Library/PrivilegedHelperTools/<id>/openconnect.new`.
    CopyNew,
    /// `Library/PrivilegedHelperTools/<id>/openconnect.old`.
    CopyOld,
    /// `Library/PrivilegedHelperTools/<id>` (only when empty).
    CopyDir,
    /// `Library/LaunchDaemons/<id>.helper.plist`.
    Plist,
    /// `Library/PrivilegedHelperTools/<id>.helper`.
    HelperBinary,
    /// `Library/Application Support/<id>/installed-by.toml`.
    InstalledBy,
    /// `Library/Application Support/<id>/installed-by.toml.new`.
    InstalledByNew,
    /// `Library/Application Support/<id>` (only when empty).
    DataDir,
}

impl Target {
    /// Every target, in removal order (the plist before the Helper binary: a Helper killed
    /// after the plist step is restarted by launchd and finishes).
    pub const ORDER: [Self; 11] = [
        Self::KillSwitchState,
        Self::KillSwitchStateNew,
        Self::Copy,
        Self::CopyNew,
        Self::CopyOld,
        Self::CopyDir,
        Self::Plist,
        Self::HelperBinary,
        Self::InstalledBy,
        Self::InstalledByNew,
        Self::DataDir,
    ];

    /// How it is deleted.
    #[must_use]
    pub const fn kind(self) -> TargetKind {
        match self {
            Self::Copy | Self::CopyNew | Self::CopyOld => TargetKind::Entry,
            Self::CopyDir | Self::DataDir => TargetKind::EmptyDir,
            Self::KillSwitchState
            | Self::KillSwitchStateNew
            | Self::Plist
            | Self::HelperBinary
            | Self::InstalledBy
            | Self::InstalledByNew => TargetKind::File,
        }
    }

    /// The log text of the step.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::KillSwitchState => "killswitch_state",
            Self::KillSwitchStateNew => "killswitch_state_new",
            Self::Copy => "copy",
            Self::CopyNew => "copy_new",
            Self::CopyOld => "copy_old",
            Self::CopyDir => "copy_dir",
            Self::Plist => "plist",
            Self::HelperBinary => "helper_binary",
            Self::InstalledBy => "installed_by",
            Self::InstalledByNew => "installed_by_new",
            Self::DataDir => "data_dir",
        }
    }
}

/// The deletion targets under one root (`/` in production): built only from the root and
/// [`BUNDLE_ID`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovalPaths {
    root: PathBuf,
}

impl RemovalPaths {
    /// The targets under `root`.
    #[must_use]
    pub fn under(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
        }
    }

    /// The directory holding the record and the kill-switch state:
    /// `<root>/Library/Application Support/<id>`.
    #[must_use]
    pub fn data_dir(&self) -> PathBuf {
        self.root
            .join("Library/Application Support")
            .join(BUNDLE_ID)
    }

    /// The path of `target`.
    #[must_use]
    pub fn path(&self, target: Target) -> PathBuf {
        let tools = self.root.join("Library/PrivilegedHelperTools");
        let copy_dir = tools.join(BUNDLE_ID);
        let data = self.data_dir();
        match target {
            Target::KillSwitchState => data.join("killswitch.toml"),
            Target::KillSwitchStateNew => data.join("killswitch.toml.new"),
            Target::Copy => copy_dir.join("openconnect"),
            Target::CopyNew => copy_dir.join("openconnect.new"),
            Target::CopyOld => copy_dir.join("openconnect.old"),
            Target::CopyDir => copy_dir,
            Target::Plist => self
                .root
                .join("Library/LaunchDaemons")
                .join(format!("{BUNDLE_ID}.helper.plist")),
            Target::HelperBinary => tools.join(format!("{BUNDLE_ID}.helper")),
            Target::InstalledBy => data.join(INSTALLED_BY),
            Target::InstalledByNew => data.join(format!("{INSTALLED_BY}.new")),
            Target::DataDir => data,
        }
    }

    /// Every target with its path, in [`Target::ORDER`].
    #[must_use]
    pub fn targets(&self) -> Vec<(Target, PathBuf)> {
        Target::ORDER.iter().map(|t| (*t, self.path(*t))).collect()
    }

    /// The launchd job label, `<id>.helper`.
    #[must_use]
    pub fn label() -> String {
        format!("{BUNDLE_ID}.helper")
    }
}

#[cfg(test)]
mod tests;
