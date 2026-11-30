//! What the root Helper runs and with which arguments (task 005).
//!
//! - [`paths`]: the root-owned copy under `/Library/PrivilegedHelperTools/<bundle id>/openconnect/`
//!   and the files in it the Helper names (openconnect, vpnc-script and the vpnc-wrapper, task
//!   025; task 031).
//! - [`copy`]: the copy's manifest format and the owner / mode / kind rules of the Helper's copy
//!   check (task 031).
//! - [`routing_env`]: the routing `OCUI_*` variables the Helper gives openconnect for the
//!   wrapper (task 025).
//! - [`dns_env`]: the DNS `OCUI_*` variables (task 026).
//! - [`profile_env`]: both, in that order: the one value the Helper's environment builder takes
//!   (task 026).
//! - [`args`]: the argument builder; its only inputs are 001's validated Profile fields and an
//!   [`AuthInput`] that carries no secret.
//! - [`version`]: the `--version` first-line rule (`OpenConnect version v9.N`).
//! - [`pin`]: the pure owner / mode / kind rule a file and its parent directory must pass, and
//!   [`check_pinned_path`], the `lstat` check the Agent's SSO sign-in runs on the copy's
//!   `bin/openconnect` (task 020).
//! - [`sso`]: the Agent's SSO `--authenticate` argv and its stdout rule (task 020).
//! - [`parser`]: openconnect's stdout / stderr lines → typed [`Signal`]s (task 007).
//! - [`prompt`]: the stderr prompt tracker and the prompt kinds (task 018).
//!
//! All of it is pure except [`check_pinned_path`] (`std` `lstat` calls; the caller passes its OS
//! ACL read): the Helper's `platform/copy_check` reads the copy, its `platform/openconnect` runs
//! `--version`, and its drain tasks feed the parser.

pub mod args;
pub mod copy;
pub mod dns_env;
pub mod parser;
pub mod paths;
pub mod pin;
pub mod profile_env;
pub mod prompt;
pub mod routing_env;
pub mod sso;
pub mod version;

pub use args::{AuthInput, EXTERNAL_BROWSER, PROBE_PIN, build};
pub use dns_env::DnsEnv;
pub use parser::{
    LineEnd, LineReader, MAX_LINE, OutputMode, OutputParser, Parser, Signal, Stream, TLS_PASSED,
    TRUST_HINT,
};
pub use pin::{FileKind, FileMeta, PinReason, PinnedFile, check_pinned};
#[cfg(unix)]
pub use pin::{check_pinned_path, file_meta};
pub use profile_env::ProfileEnv;
pub use prompt::{PROMPT_STALL, Prompt, PromptKind, PromptTracker};
pub use routing_env::RoutingEnv;
pub use version::{
    MAX_VERSION_OUTPUT, OpenconnectVersion, VERSION_DEADLINE, VersionError, parse_version_output,
};
