//! The Profile: one saved VPN endpoint, its field types and the `profiles.toml` store.
//!
//! Every field value is a type whose only constructor is its parser ([`ProfileFields::parse`] for
//! a whole Profile), so a [`Profile`] holds only values that passed the rules of task 001 §6. The
//! codec ([`codec`]) reads and writes `profiles.toml` (`schema_version = 1`, `[[profile]]` tables)
//! and the store ([`ProfileStore`], Unix) keeps it in a directory the caller passes in, saved by
//! temp file + fsync + rename. No field can hold a secret.

pub mod codec;
mod field;
mod model;
mod options;
mod protocol;
mod server_url;
#[cfg(unix)]
mod store;
mod text;

pub use codec::{EncodeError, LoadError, PROFILE_KEYS, decode, encode};
pub use field::{Field, FieldError, Reason};
pub use model::{Profile, ProfileFields, ProfileId, ProfileInput};
pub use options::{Fingerprint, ProfileOptions, ReconnectTimeout};
pub use protocol::Protocol;
pub use server_url::{MAX_SERVER_URL_BYTES, ServerUrl};
#[cfg(unix)]
pub use store::{ProfileStore, StoreError, TEMP_FILE_NAME};
pub use text::{AuthGroup, ProfileName, Username};

/// The most Profiles a store holds; a file with more is refused, and add/duplicate at this count
/// return [`StoreError::TooManyProfiles`].
pub const MAX_PROFILES: usize = 100;

/// The largest `profiles.toml` read, in bytes (1 MiB); a larger file is refused before parsing.
pub const MAX_FILE_BYTES: u64 = 1_048_576;

/// The store's file name inside its directory.
pub const FILE_NAME: &str = "profiles.toml";

/// The `schema_version` this build reads and writes.
pub const SCHEMA_VERSION: i64 = 1;
