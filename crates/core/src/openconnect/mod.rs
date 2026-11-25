//! What the root Helper runs and with which arguments (task 005).
//!
//! - [`paths`]: the two pinned, root-owned files under `/Library/PrivilegedHelperTools/`.
//! - [`args`]: the argument builder; its only inputs are 001's validated Profile fields and an
//!   [`AuthInput`] that carries no secret.
//! - [`version`]: the `--version` first-line rule (`OpenConnect version v9.N`).
//! - [`pin`]: the pure owner / mode / kind rule a pinned file and its parent directory must pass.
//!
//! All of it is pure: the Helper's `platform/openconnect` does the `lstat` calls and runs
//! `--version`.

pub mod args;
pub mod paths;
pub mod pin;
pub mod version;

pub use args::{AuthInput, build};
pub use pin::{FileKind, FileMeta, PinReason, PinnedFile, check_pinned};
pub use version::{
    MAX_VERSION_OUTPUT, OpenconnectVersion, VERSION_DEADLINE, VersionError, parse_version_output,
};
