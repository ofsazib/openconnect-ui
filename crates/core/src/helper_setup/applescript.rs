//! The `osascript` argument builder (task 029, guard G1): what reaches the root install.
//!
//! Invariant: `osascript` gets exactly three arguments, `/usr/bin/osascript`, `-e` and one
//! `AppleScript` `do shell script` whose shell command is `/bin/bash`, the bundled script's real
//! path and (install) the decimal uid, each single-quoted. Threat: argument, `AppleScript` or
//! shell injection through the app path or the uid. Not covered: a modified bundle the user
//! approves, or a path swapped between the check and `osascript`'s open (task Known limit 1).
//!
//! Passes (closed allow-list): a [`CheckedScript`], whose one constructor accepts only the path
//! `<bundle>/Contents/Resources/helper/<install.sh | uninstall.sh>` byte for byte, UTF-8, at
//! most [`MAX_SCRIPT_PATH`] bytes, with no byte 0x00–0x1f or 0x7f; and an [`AllowedUid`]
//! (1..=4294967294, built only from a `u32`). Every other path is `OutsideBundle`.

use std::fmt;
use std::path::Path;

use super::{Refusal, ScriptKind};

/// The longest script path, in bytes (the install script's `valid_src_path` limit).
pub const MAX_SCRIPT_PATH: usize = 900;

/// The program the Agent runs for the administrator prompt.
pub const OSASCRIPT: &str = "/usr/bin/osascript";

/// The administrator prompt's text for an install or update.
pub const INSTALL_PROMPT: &str =
    "OpenConnect UI needs to install its Helper. Updating stops a VPN connection that is up.";

/// The administrator prompt's text for a removal.
pub const REMOVE_PROMPT: &str =
    "OpenConnect UI needs to remove its Helper. A VPN connection that is up stops.";

/// The suffix every built `AppleScript` ends with.
pub const ADMIN_SUFFIX: &str = " with administrator privileges";

/// A uid a Helper may allow: 1..=4294967294 (0 is root, 4294967295 is `(uid_t)-1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AllowedUid(u32);

impl AllowedUid {
    /// `Some` for 1..=4294967294.
    #[must_use]
    pub const fn new(uid: u32) -> Option<Self> {
        if uid == 0 || uid == u32::MAX {
            None
        } else {
            Some(Self(uid))
        }
    }

    /// The uid.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl fmt::Display for AllowedUid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A bundled script path that passed the checks of [`CheckedScript::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedScript {
    kind: ScriptKind,
    path: String,
}

/// `true` when `p` is absolute, not `/`, without a trailing `/`, and each `/`-separated part
/// is non-empty and not `.` or `..`.
fn plain_absolute(p: &[u8]) -> bool {
    let Some(rest) = p.strip_prefix(b"/") else {
        return false;
    };
    !rest.is_empty()
        && rest
            .split(|b| *b == b'/')
            .all(|part| !part.is_empty() && part != b"." && part != b"..")
}

impl CheckedScript {
    /// Checks `script_real` (a realpath) against `bundle_real` (the running app's realpath).
    ///
    /// # Errors
    /// `OutsideBundle` unless `script_real` is, byte for byte,
    /// `<bundle_real>/Contents/Resources/helper/<kind's file name>` with `bundle_real` a plain
    /// absolute path; then `NotUtf8`, `TooLong`, `ControlChar`.
    pub fn new(kind: ScriptKind, bundle_real: &Path, script_real: &Path) -> Result<Self, Refusal> {
        let bundle = bundle_real.as_os_str().as_encoded_bytes();
        let script = script_real.as_os_str().as_encoded_bytes();
        let mut expected = bundle.to_vec();
        expected.extend_from_slice(b"/Contents/Resources/helper/");
        expected.extend_from_slice(kind.file_name().as_bytes());
        if !plain_absolute(bundle) || script != expected.as_slice() {
            return Err(Refusal::OutsideBundle);
        }
        let path = std::str::from_utf8(script).map_err(|_| Refusal::NotUtf8)?;
        if path.len() > MAX_SCRIPT_PATH {
            return Err(Refusal::TooLong);
        }
        if path.bytes().any(|b| b < 0x20 || b == 0x7f) {
            return Err(Refusal::ControlChar);
        }
        Ok(Self {
            kind,
            path: path.to_owned(),
        })
    }

    /// The script's kind.
    #[must_use]
    pub const fn kind(&self) -> ScriptKind {
        self.kind
    }

    /// The checked path.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }
}

/// The script's arguments (closed list): the install script takes the uid, the uninstall
/// script none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptArgs {
    /// `install.sh <uid>`.
    Install(AllowedUid),
    /// `uninstall.sh`.
    Uninstall,
}

/// The `osascript` argv, built only by [`admin_argv`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminArgv([String; 3]);

impl AdminArgv {
    /// `[/usr/bin/osascript, -e, <AppleScript>]`.
    #[must_use]
    pub const fn as_slice(&self) -> &[String; 3] {
        &self.0
    }
}

/// `s` in single quotes for `/bin/sh`: each `'` becomes `'\''`.
fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// `s` as the inside of an `AppleScript` string literal: `\` → `\\`, then `"` → `\"`.
fn as_literal(s: &str) -> String {
    s.replace('\\', r"\\").replace('"', "\\\"")
}

/// The argv that runs `script` with `args` through the administrator prompt.
///
/// # Errors
/// `OutsideBundle` when `args` doesn't match the script's kind.
pub fn admin_argv(script: &CheckedScript, args: ScriptArgs) -> Result<AdminArgv, Refusal> {
    let (sh, prompt) = match (script.kind, args) {
        (ScriptKind::Install, ScriptArgs::Install(uid)) => (
            format!(
                "/bin/bash {} {}",
                sh_quote(&script.path),
                sh_quote(&uid.to_string())
            ),
            INSTALL_PROMPT,
        ),
        (ScriptKind::Uninstall, ScriptArgs::Uninstall) => (
            format!("/bin/bash {}", sh_quote(&script.path)),
            REMOVE_PROMPT,
        ),
        (ScriptKind::Install, ScriptArgs::Uninstall)
        | (ScriptKind::Uninstall, ScriptArgs::Install(_)) => return Err(Refusal::OutsideBundle),
    };
    let text = format!(
        "do shell script \"{}\" with prompt \"{}\"{ADMIN_SUFFIX}",
        as_literal(&sh),
        as_literal(prompt)
    );
    Ok(AdminArgv([OSASCRIPT.to_owned(), "-e".to_owned(), text]))
}
