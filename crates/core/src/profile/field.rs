//! Field names and refusal reasons: closed enums, so an error never carries a field's value.

use std::fmt;

/// A key of `profiles.toml` (closed list). `Display` prints the key as written in the file;
/// the three keys of a Profile's `routing` table (task 025) print with a `routing.` prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Field {
    /// Top-level `schema_version`.
    SchemaVersion,
    /// Top-level `profile` (the `[[profile]]` array).
    Profile,
    /// `id`.
    Id,
    /// `name`.
    Name,
    /// `server_url`.
    ServerUrl,
    /// `protocol`.
    Protocol,
    /// `auth` (task 020; `schema_version` 2).
    Auth,
    /// `username`.
    Username,
    /// `auth_group`.
    AuthGroup,
    /// `reconnect_timeout_secs`.
    ReconnectTimeoutSecs,
    /// `server_fingerprint`.
    ServerFingerprint,
    /// `routing`: the Profile's routing table (task 025; `schema_version` 3).
    Routing,
    /// `mode` inside `routing` (task 025).
    RoutingMode,
    /// `include` inside `routing` (task 025).
    RoutingInclude,
    /// `extra` inside `routing` (task 025).
    RoutingExtra,
}

impl Field {
    /// The key as written in `profiles.toml` (inside the `routing` table for `RoutingMode`,
    /// `RoutingInclude` and `RoutingExtra`).
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::SchemaVersion => "schema_version",
            Self::Profile => "profile",
            Self::Id => "id",
            Self::Name => "name",
            Self::ServerUrl => "server_url",
            Self::Protocol => "protocol",
            Self::Auth => "auth",
            Self::Username => "username",
            Self::AuthGroup => "auth_group",
            Self::ReconnectTimeoutSecs => "reconnect_timeout_secs",
            Self::ServerFingerprint => "server_fingerprint",
            Self::Routing => "routing",
            Self::RoutingMode => "mode",
            Self::RoutingInclude => "include",
            Self::RoutingExtra => "extra",
        }
    }
}

impl fmt::Display for Field {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::RoutingMode => "routing.mode",
            Self::RoutingInclude => "routing.include",
            Self::RoutingExtra => "routing.extra",
            other => other.key(),
        })
    }
}

/// Why a value was refused (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Reason {
    /// The value is empty.
    Empty,
    /// The value is longer than its limit.
    TooLong,
    /// The value holds a control character.
    ControlChar,
    /// The value holds whitespace.
    Whitespace,
    /// The value starts with `-`.
    LeadingDash,
    /// Another Profile already uses this name (ignoring case).
    NotUnique,
    /// The value is not on the field's closed list.
    NotInList,
    /// The number is outside the field's range.
    OutOfRange,
    /// The value does not have the field's format.
    BadFormat,
    /// The URL scheme is not `https`.
    Scheme,
    /// The URL holds user info (`user@`).
    UserInfo,
    /// The URL holds a query (`?`).
    Query,
    /// The URL holds a fragment (`#`).
    Fragment,
    /// The URL host is empty.
    EmptyHost,
    /// The URL host is not a DNS name, an IPv4 address or a bracketed IPv6 address.
    BadHost,
    /// The URL's `[` has no `]`.
    UnclosedBracket,
    /// The URL port is not 1–65535.
    BadPort,
    /// The URL path holds a character outside its allow-list.
    BadPath,
    /// The value is not supported with the Profile's other fields (task 020: `auth = "sso"`
    /// with a protocol other than `anyconnect`; task 025: `routing.include` entries with
    /// `mode = "server"`).
    NotSupported,
    /// A network's address has bits set past its prefix length (task 025).
    HostBits,
    /// A network overlaps a reserved range: loopback, link-local, multicast or unspecified
    /// (task 025, closed list in `profile::routing`).
    Reserved,
    /// A network parses but is not written in its canonical form (task 025).
    NotCanonical,
    /// The value repeats an earlier entry (task 025: a network in both route lists, or twice in one).
    Duplicate,
    /// The list holds more entries than its limit (task 025: 64 networks).
    TooMany,
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "empty",
            Self::TooLong => "too long",
            Self::ControlChar => "control character",
            Self::Whitespace => "whitespace",
            Self::LeadingDash => "starts with '-'",
            Self::NotUnique => "already used by another Profile",
            Self::NotInList => "not an allowed value",
            Self::OutOfRange => "out of range",
            Self::BadFormat => "bad format",
            Self::Scheme => "scheme is not https",
            Self::UserInfo => "user info is not allowed",
            Self::Query => "query is not allowed",
            Self::Fragment => "fragment is not allowed",
            Self::EmptyHost => "empty host",
            Self::BadHost => "bad host",
            Self::UnclosedBracket => "unclosed '['",
            Self::BadPort => "bad port",
            Self::BadPath => "bad path",
            Self::NotSupported => "not supported with the Profile's other fields",
            Self::HostBits => "host bits set",
            Self::Reserved => "reserved range",
            Self::NotCanonical => "not in canonical form",
            Self::Duplicate => "duplicate entry",
            Self::TooMany => "too many entries",
        })
    }
}

/// A refused field: which field and why, never its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
#[error("field `{field}`: {reason}")]
pub struct FieldError {
    /// The refused field.
    pub field: Field,
    /// Why it was refused.
    pub reason: Reason,
}

impl FieldError {
    /// A refusal of `field` for `reason`.
    #[must_use]
    pub const fn new(field: Field, reason: Reason) -> Self {
        Self { field, reason }
    }
}
