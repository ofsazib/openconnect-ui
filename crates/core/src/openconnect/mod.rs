//! What the root Helper runs and with which arguments (task 005).
//!
//! - [`paths`]: the two pinned, root-owned files under `/Library/PrivilegedHelperTools/`.
//! - [`args`]: the argument builder; its only inputs are 001's validated Profile fields and an
//!   [`AuthInput`] that carries no secret.
//! - [`version`]: the `--version` first-line rule (`OpenConnect version v9.N`).
//! - [`pin`]: the pure owner / mode / kind rule a pinned file and its parent directory must pass.
//! - [`parser`]: openconnect's stdout / stderr lines → typed [`Signal`]s (task 007).
//! - [`prompt`]: the stderr prompt tracker and the prompt kinds (task 018).
//!
//! All of it is pure: the Helper's `platform/openconnect` does the `lstat` calls and runs
//! `--version`, and its drain tasks feed the parser.

pub mod args;
pub mod parser;
pub mod paths;
pub mod pin;
pub mod prompt;
pub mod version;

pub use args::{AuthInput, PROBE_PIN, build};
pub use parser::{
    LineEnd, LineReader, MAX_LINE, OutputMode, OutputParser, Parser, Signal, Stream, TLS_PASSED,
    TRUST_HINT,
};
pub use pin::{FileKind, FileMeta, PinReason, PinnedFile, check_pinned};
pub use prompt::{PROMPT_STALL, Prompt, PromptKind, PromptTracker};
pub use version::{
    MAX_VERSION_OUTPUT, OpenconnectVersion, VERSION_DEADLINE, VersionError, parse_version_output,
};
