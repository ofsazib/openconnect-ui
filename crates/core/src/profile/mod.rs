//! The Profile: one saved VPN endpoint, its field types and the `profiles.toml` store.
//!
//! Each text, URL and option field is a newtype whose constructor is its parser, and `protocol` is
//! a closed enum; [`ProfileFields::parse`] builds a whole Profile's fields from raw input, so a
//! [`Profile`] holds values that passed the rules of task 001 §6. The
//! codec ([`codec`]) reads and writes `profiles.toml` (`schema_version = 4`, `[[profile]]` tables
//! each with a `routing` and a `dns` table; v1, v2 and v3 files are migrated on load, tasks 020,
//! 025 and 026)
//! and the store ([`ProfileStore`], Unix) keeps it in a directory the caller passes in, saved by
//! temp file + fsync + rename. No field can hold a secret.

mod auth;
pub mod codec;
mod dns;
mod field;
mod model;
mod options;
mod protocol;
mod routing;
mod server_url;
#[cfg(unix)]
mod store;
#[cfg(test)]
pub(crate) mod test_shapes;
mod text;

pub use auth::{Auth, ConnectKind, connect_kind};
pub use codec::{
    DNS_KEYS, EncodeError, LoadError, PROFILE_KEYS, PROFILE_KEYS_V1, PROFILE_KEYS_V2,
    PROFILE_KEYS_V3, PROFILE_KEYS_V4, ROUTING_KEYS, decode, encode,
};
pub use dns::{
    Dns, DnsError, DnsInput, DnsMode, DnsServer, MAX_DNS_SERVERS, MAX_DOMAIN_BYTES,
    MAX_DOMAIN_INPUT_BYTES, MAX_LABEL_BYTES, MAX_SEARCH_DOMAINS, MAX_SERVER_BYTES,
    RESERVED_SERVERS, SearchDomain,
};
pub use field::{Field, FieldError, Reason};
pub use model::{PinnedProfile, Profile, ProfileFields, ProfileId, ProfileInput, SsoProfile};
pub use options::{Fingerprint, PIN_PREFIX, ProfileOptions, ReconnectTimeout};
pub use protocol::Protocol;
pub use routing::{
    Cidr, MAX_CIDR_BYTES, MAX_ROUTES, RESERVED, Routing, RoutingError, RoutingInput, RoutingMode,
};
pub(crate) use server_url::dns_host;
pub use server_url::{MAX_SERVER_URL_BYTES, ServerUrl};
#[cfg(unix)]
pub use store::{ProfileStore, StoreError, TEMP_FILE_NAME};
pub use text::{AuthGroup, MAX_NAME_CHARS, ProfileName, Username};

/// The most Profiles a store holds; a file with more is refused, and add/duplicate at this count
/// return [`StoreError::TooManyProfiles`].
pub const MAX_PROFILES: usize = 100;

/// The largest `profiles.toml` read, in bytes (2 MiB, task 026: 100 Profiles at every list cap
/// fit); a larger file is refused before parsing.
pub const MAX_FILE_BYTES: u64 = 2_097_152;

/// The store's file name inside its directory.
pub const FILE_NAME: &str = "profiles.toml";

/// The `schema_version` this build writes (and reads as is); versions 1, 2 and 3 are migrated
/// on load (a v1 Profile gets `auth = "password"`, task 020; every v1 and v2 Profile gets
/// `routing` mode `server` with empty lists, task 025; every v1, v2 and v3 Profile gets `dns`
/// mode `server` with empty lists, task 026).
pub const SCHEMA_VERSION: i64 = 5;
