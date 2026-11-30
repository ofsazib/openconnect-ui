//! A Profile's DNS override (task 026): the servers and search domains that replace the
//! gateway's while connected.
//!
//! [`Dns`] holds a [`DnsMode`] (`server`: openconnect's values untouched; `custom`: the lists
//! below), the [`DnsServer`]s (1–[`MAX_DNS_SERVERS`] in `custom`, none in `server`) and the
//! [`SearchDomain`]s (0–[`MAX_SEARCH_DOMAINS`] in `custom`, none in `server`). Each type has
//! private fields and one constructor, so a stored or wired value always passed these rules:
//!
//! - **Server** (closed list of what passes): an address Rust std's `Ipv4Addr` / `Ipv6Addr`
//!   parses (at most [`MAX_SERVER_BYTES`] of text), outside [`RESERVED_SERVERS`]: `0.0.0.0/8`,
//!   `127.0.0.0/8`, `169.254.0.0/16`, `224.0.0.0/4`, `240.0.0.0/4`, `::/16`, `fe80::/10`,
//!   `ff00::/8`. It is stored as std's `Display` of the parsed address (IPv6 lowercase,
//!   compressed). Anything std does not parse is `BadFormat`.
//! - **Search domain**: converted by UTS 46 with the STD3 rules (`idna`: lower-cased, IDN labels
//!   as punycode), then 1–[`MAX_DOMAIN_BYTES`] bytes of labels separated by `.`, each label
//!   1–[`MAX_LABEL_BYTES`] bytes of `a-z 0-9 -` not starting or ending with `-`, and a last label
//!   that is not all digits. No empty label, so no leading, trailing or doubled dot. Stored as
//!   the converted text.
//! - **Lists**: no value twice in one list (compared as stored: `Duplicate`, on the later entry);
//!   a count over the cap is `TooMany`, checked before any entry.
//!
//! `Debug` of every type here prints the mode, the address family and counts, never a value.

use std::collections::HashSet;
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use idna::AsciiDenyList;

use super::field::{Field, FieldError, Reason};
use super::routing::{RESERVED_V4, RESERVED_V6, overlaps};

/// The most DNS servers a Profile holds.
pub const MAX_DNS_SERVERS: usize = 4;
/// The most search domains a Profile holds.
pub const MAX_SEARCH_DOMAINS: usize = 8;
/// The longest server text read, in bytes: the longest text std's `Ipv6Addr` parses
/// (`ffff:ffff:ffff:ffff:ffff:ffff:255.255.255.255`).
pub const MAX_SERVER_BYTES: usize = 45;
/// The longest stored search domain, in bytes.
pub const MAX_DOMAIN_BYTES: usize = 253;
/// The longest label of a search domain, in bytes.
pub const MAX_LABEL_BYTES: usize = 63;
/// The longest search-domain input read before conversion, in bytes.
pub const MAX_DOMAIN_INPUT_BYTES: usize = 1024;

/// The ranges a DNS server may not be in (closed list): "this network", loopback, link-local,
/// multicast, and reserved plus broadcast for IPv4; `::/16` (unspecified, loopback, IPv4-mapped
/// and IPv4-compatible), link-local and multicast for IPv6.
pub const RESERVED_SERVERS: [&str; 8] = [
    "0.0.0.0/8",
    "127.0.0.0/8",
    "169.254.0.0/16",
    "224.0.0.0/4",
    "240.0.0.0/4",
    "::/16",
    "fe80::/10",
    "ff00::/8",
];

/// `240.0.0.0/4`: reserved, with the broadcast address (not unicast).
const CLASS_E: (u32, u8) = (0xf000_0000, 4);

/// One validated DNS server (see the module docs for the rule).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct DnsServer(IpAddr);

impl DnsServer {
    /// Parses one server. Steps, in order: empty → `Empty`; over [`MAX_SERVER_BYTES`] →
    /// `TooLong`; text holding `:` through `Ipv6Addr`, any other through `Ipv4Addr`, a parse
    /// failure → `BadFormat`; inside [`RESERVED_SERVERS`] → `Reserved`.
    ///
    /// # Errors
    ///
    /// The [`Reason`] of the first refused step.
    pub fn parse(text: &str) -> Result<Self, Reason> {
        if text.is_empty() {
            return Err(Reason::Empty);
        }
        if text.len() > MAX_SERVER_BYTES {
            return Err(Reason::TooLong);
        }
        let addr = if text.contains(':') {
            IpAddr::V6(text.parse::<Ipv6Addr>().map_err(|_| Reason::BadFormat)?)
        } else {
            IpAddr::V4(text.parse::<Ipv4Addr>().map_err(|_| Reason::BadFormat)?)
        };
        let reserved = match addr {
            IpAddr::V4(a) => {
                let bits = u128::from(a.to_bits());
                RESERVED_V4
                    .iter()
                    .chain(std::iter::once(&CLASS_E))
                    .any(|&(r, rl)| overlaps(32, bits, 32, u128::from(r), rl))
            }
            IpAddr::V6(a) => RESERVED_V6
                .iter()
                .any(|&(r, rl)| overlaps(128, a.to_bits(), 128, r, rl)),
        };
        if reserved {
            return Err(Reason::Reserved);
        }
        Ok(Self(addr))
    }

    /// `true` for an IPv6 server.
    #[must_use]
    pub const fn is_v6(&self) -> bool {
        matches!(self.0, IpAddr::V6(_))
    }

    /// The value the Helper gives the vpnc-wrapper (task 026): IPv4 as its stored text; IPv6
    /// fully expanded, 8 groups of 4 lowercase hex digits joined by `:`.
    #[must_use]
    pub fn env_value(&self) -> String {
        match self.0 {
            IpAddr::V4(a) => a.to_string(),
            IpAddr::V6(a) => a
                .segments()
                .iter()
                .map(|g| format!("{g:04x}"))
                .collect::<Vec<_>>()
                .join(":"),
        }
    }
}

/// The stored text (std's `Display`).
impl fmt::Display for DnsServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

impl fmt::Debug for DnsServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.is_v6() {
            "DnsServer(v6)"
        } else {
            "DnsServer(v4)"
        })
    }
}

/// One validated search domain (see the module docs for the rule).
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct SearchDomain(String);

impl SearchDomain {
    /// Parses one search domain. Steps, in order: empty → `Empty`; over
    /// [`MAX_DOMAIN_INPUT_BYTES`] → `TooLong`; a control character → `ControlChar`; whitespace →
    /// `Whitespace`; refused by UTS 46 (STD3) → `BadFormat`; the converted text over
    /// [`MAX_DOMAIN_BYTES`] → `TooLong`; then per label: empty → `BadFormat`, over
    /// [`MAX_LABEL_BYTES`] → `TooLong`, a leading or trailing `-` or a byte outside `a-z 0-9 -` →
    /// `BadFormat`; a last label of digits only → `BadFormat`.
    ///
    /// # Errors
    ///
    /// The [`Reason`] of the first refused step.
    pub fn parse(text: &str) -> Result<Self, Reason> {
        if text.is_empty() {
            return Err(Reason::Empty);
        }
        if text.len() > MAX_DOMAIN_INPUT_BYTES {
            return Err(Reason::TooLong);
        }
        if text.chars().any(char::is_control) {
            return Err(Reason::ControlChar);
        }
        if text.chars().any(char::is_whitespace) {
            return Err(Reason::Whitespace);
        }
        let ascii = idna::domain_to_ascii_cow(text.as_bytes(), AsciiDenyList::STD3)
            .map_err(|_| Reason::BadFormat)?;
        if ascii.len() > MAX_DOMAIN_BYTES {
            return Err(Reason::TooLong);
        }
        let labels: Vec<&str> = ascii.split('.').collect();
        for l in &labels {
            if l.is_empty() {
                return Err(Reason::BadFormat);
            }
            if l.len() > MAX_LABEL_BYTES {
                return Err(Reason::TooLong);
            }
            let ldh = !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
            if !ldh {
                return Err(Reason::BadFormat);
            }
        }
        if labels
            .last()
            .is_some_and(|l| l.bytes().all(|b| b.is_ascii_digit()))
        {
            return Err(Reason::BadFormat);
        }
        Ok(Self(ascii.into_owned()))
    }

    /// The stored text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SearchDomain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SearchDomain(<redacted>)")
    }
}

/// Whose DNS is used while connected (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DnsMode {
    /// The gateway's (openconnect's values untouched).
    #[default]
    Server,
    /// The Profile's servers and search domains.
    Custom,
}

impl DnsMode {
    /// Every mode.
    pub const ALL: [Self; 2] = [Self::Server, Self::Custom];

    /// The value as written in `profiles.toml`, on the wire and in `OCUI_DNS_MODE`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Server => "server",
            Self::Custom => "custom",
        }
    }
}

impl TryFrom<&str> for DnsMode {
    type Error = FieldError;

    /// Exactly `server` or `custom`; anything else is `dns.mode` / `NotInList`.
    fn try_from(value: &str) -> Result<Self, FieldError> {
        match value {
            "server" => Ok(Self::Server),
            "custom" => Ok(Self::Custom),
            _ => Err(FieldError::new(Field::DnsMode, Reason::NotInList)),
        }
    }
}

/// Raw, unvalidated DNS values (a form, `profiles.toml` or the wire). `Default` is `server` mode
/// with empty lists. `Debug` prints the mode and the two counts only.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct DnsInput {
    /// `mode`; `None` is `server`.
    pub mode: Option<String>,
    /// `servers`.
    pub servers: Vec<String>,
    /// `search_domains`.
    pub search_domains: Vec<String>,
}

impl fmt::Debug for DnsInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DnsInput")
            .field("mode", &self.mode)
            .field("servers", &self.servers.len())
            .field("search_domains", &self.search_domains.len())
            .finish()
    }
}

/// A refused DNS value: the field error and, for a refused entry, its index in its list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DnsError {
    /// The field and the reason.
    pub error: FieldError,
    /// The index of the refused entry in its list (`None` for the mode or a whole list).
    pub index: Option<usize>,
}

/// A Profile's validated DNS override (module docs).
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Dns {
    mode: DnsMode,
    servers: Vec<DnsServer>,
    search_domains: Vec<SearchDomain>,
}

/// Checks one list: the count, then each entry through `parse`, then duplicates against the
/// earlier entries.
fn list<T: Eq + std::hash::Hash + Clone>(
    field: Field,
    raw: &[String],
    max: usize,
    parse: fn(&str) -> Result<T, Reason>,
) -> Result<Vec<T>, DnsError> {
    if raw.len() > max {
        return Err(DnsError {
            error: FieldError::new(field, Reason::TooMany),
            index: None,
        });
    }
    let mut seen = HashSet::new();
    raw.iter()
        .enumerate()
        .map(|(i, text)| {
            let at = |reason| DnsError {
                error: FieldError::new(field, reason),
                index: Some(i),
            };
            let v = parse(text).map_err(at)?;
            if seen.insert(v.clone()) {
                Ok(v)
            } else {
                Err(at(Reason::Duplicate))
            }
        })
        .collect()
}

impl Dns {
    /// Validates `input`: the mode, then `servers` (count, each entry, duplicates), then
    /// `search_domains` likewise, then the mode rules (`custom` with no server → `dns.servers` /
    /// `Empty`; `server` with a server → `dns.servers` / `NotSupported`, with a search domain →
    /// `dns.search_domains` / `NotSupported`).
    ///
    /// # Errors
    ///
    /// The first refusal, with the entry's index when an entry was refused.
    pub fn check(input: &DnsInput) -> Result<Self, DnsError> {
        let whole = |field, reason| DnsError {
            error: FieldError::new(field, reason),
            index: None,
        };
        let mode = input
            .mode
            .as_deref()
            .map_or(Ok(DnsMode::Server), DnsMode::try_from)
            .map_err(|error| DnsError { error, index: None })?;
        let servers = list(
            Field::DnsServers,
            &input.servers,
            MAX_DNS_SERVERS,
            DnsServer::parse,
        )?;
        let search_domains = list(
            Field::DnsSearchDomains,
            &input.search_domains,
            MAX_SEARCH_DOMAINS,
            SearchDomain::parse,
        )?;
        match mode {
            DnsMode::Custom if servers.is_empty() => {
                return Err(whole(Field::DnsServers, Reason::Empty));
            }
            DnsMode::Server if !servers.is_empty() => {
                return Err(whole(Field::DnsServers, Reason::NotSupported));
            }
            DnsMode::Server if !search_domains.is_empty() => {
                return Err(whole(Field::DnsSearchDomains, Reason::NotSupported));
            }
            DnsMode::Custom | DnsMode::Server => {}
        }
        Ok(Self {
            mode,
            servers,
            search_domains,
        })
    }

    /// [`Dns::check`] without the entry index.
    ///
    /// # Errors
    ///
    /// The [`FieldError`] of the first refusal.
    pub fn parse(input: &DnsInput) -> Result<Self, FieldError> {
        Self::check(input).map_err(|e| e.error)
    }

    /// The mode.
    #[must_use]
    pub const fn mode(&self) -> DnsMode {
        self.mode
    }

    /// The servers (empty in `server` mode).
    #[must_use]
    pub fn servers(&self) -> &[DnsServer] {
        &self.servers
    }

    /// The search domains (empty in `server` mode).
    #[must_use]
    pub fn search_domains(&self) -> &[SearchDomain] {
        &self.search_domains
    }

    /// The DNS override back as raw input (stored texts).
    #[must_use]
    pub fn to_input(&self) -> DnsInput {
        DnsInput {
            mode: Some(self.mode.as_str().to_owned()),
            servers: self.servers.iter().map(ToString::to_string).collect(),
            search_domains: self
                .search_domains
                .iter()
                .map(|d| d.as_str().to_owned())
                .collect(),
        }
    }
}

impl fmt::Debug for Dns {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Dns")
            .field("mode", &self.mode)
            .field("servers", &self.servers.len())
            .field("search_domains", &self.search_domains.len())
            .finish()
    }
}

#[cfg(test)]
#[path = "dns_tests.rs"]
mod tests;
