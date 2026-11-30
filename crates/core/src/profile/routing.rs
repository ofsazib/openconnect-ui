//! A Profile's routing (task 025): which networks go through the Tunnel.
//!
//! [`Routing`] holds a [`RoutingMode`] (`server`: the gateway's routes; `only`: the `include`
//! list) and two lists of [`Cidr`]s, `include` (`only` mode, 1–[`MAX_ROUTES`] entries; empty in
//! `server` mode) and `extra` (0–[`MAX_ROUTES`] entries, both modes). Both types have private
//! fields and one constructor each ([`Cidr::parse`], [`Routing::check`] / [`Routing::parse`]),
//! so a stored or wired route always passed this rule:
//!
//! - **CIDR** (closed list of what passes): an IPv4 network with prefix 8–32 or an IPv6 network
//!   with prefix 16–128, parsed by Rust std's `Ipv4Addr` / `Ipv6Addr`, whose text equals std's
//!   own `Display` of the parsed address followed by `/` and the prefix without a leading zero
//!   (so: no leading zeros, lowercase compressed IPv6), with every host bit zero, and not
//!   overlapping (containing or contained in) one of [`RESERVED`]: `0.0.0.0/8`, `127.0.0.0/8`,
//!   `169.254.0.0/16`, `224.0.0.0/4`, `::/16`, `fe80::/10`, `ff00::/8`. Anything std does not
//!   parse is `BadFormat`.
//! - **Lists**: at most [`MAX_ROUTES`] entries each (`TooMany`, checked before any entry), no
//!   network twice in one list or in both (`Duplicate`, reported on the later entry, `include`
//!   before `extra`). Overlap that is not equality is accepted.
//!
//! `Debug` of every type here prints the mode and counts only, never a network.

use std::collections::HashSet;
use std::fmt;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::str::FromStr;

use super::field::{Field, FieldError, Reason};

/// The most networks one route list holds.
pub const MAX_ROUTES: usize = 64;

/// The longest CIDR text accepted, in bytes: the longest canonical value,
/// `ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff/128`.
pub const MAX_CIDR_BYTES: usize = 43;

/// The reserved ranges a route may not overlap (closed list): unspecified and "this network",
/// loopback, link-local and multicast for IPv4; `::/16` (unspecified, loopback, IPv4-mapped and
/// IPv4-compatible), link-local and multicast for IPv6.
pub const RESERVED: [&str; 7] = [
    "0.0.0.0/8",
    "127.0.0.0/8",
    "169.254.0.0/16",
    "224.0.0.0/4",
    "::/16",
    "fe80::/10",
    "ff00::/8",
];

pub(super) const RESERVED_V4: [(u32, u8); 4] = [
    (0, 8),
    (0x7f00_0000, 8),
    (0xa9fe_0000, 16),
    (0xe000_0000, 4),
];
pub(super) const RESERVED_V6: [(u128, u8); 3] = [(0, 16), (0xfe80 << 112, 10), (0xff00 << 112, 8)];

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Net {
    V4(Ipv4Addr, u8),
    V6(Ipv6Addr, u8),
}

/// One validated network (see the module docs for the rule).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Cidr(Net);

/// The top `len` bits of a `width`-bit value, as a mask.
const fn mask(width: u32, len: u8) -> u128 {
    let all = if width == 128 {
        u128::MAX
    } else {
        (1u128 << width) - 1
    };
    if len == 0 {
        0
    } else {
        all & !((1u128 << (width - len as u32)) - 1)
    }
}

/// Two networks overlap iff their addresses agree on the shorter prefix.
pub(super) const fn overlaps(width: u32, a: u128, la: u8, b: u128, lb: u8) -> bool {
    let m = mask(width, if la < lb { la } else { lb });
    a & m == b & m
}

/// Strict prefix digits: `0`, or 1–3 digits without a leading zero.
fn prefix(text: &str) -> Option<u16> {
    let b = text.as_bytes();
    let ok = text == "0"
        || ((1..=3).contains(&b.len()) && b[0] != b'0' && b.iter().all(u8::is_ascii_digit));
    if ok { text.parse().ok() } else { None }
}

impl Cidr {
    /// Parses one network (module docs). Steps, in order: empty → `Empty`; over
    /// [`MAX_CIDR_BYTES`] → `TooLong`; not exactly one `/`, a prefix that is not `0` or 1–3
    /// digits without a leading zero, or an address std does not parse → `BadFormat`; a prefix
    /// outside 8–32 (IPv4) / 16–128 (IPv6) → `OutOfRange`; host bits set → `HostBits`; text not
    /// canonical → `NotCanonical`; overlapping [`RESERVED`] → `Reserved`.
    ///
    /// # Errors
    ///
    /// The [`Reason`] of the first refused step.
    pub fn parse(text: &str) -> Result<Self, Reason> {
        if text.is_empty() {
            return Err(Reason::Empty);
        }
        if text.len() > MAX_CIDR_BYTES {
            return Err(Reason::TooLong);
        }
        let mut parts = text.split('/');
        let (Some(addr), Some(len), None) = (parts.next(), parts.next(), parts.next()) else {
            return Err(Reason::BadFormat);
        };
        let len = prefix(len).ok_or(Reason::BadFormat)?;
        let (net, bits, width, range) = if addr.contains(':') {
            let a = Ipv6Addr::from_str(addr).map_err(|_| Reason::BadFormat)?;
            (Net::V6(a, 0), a.to_bits(), 128, 16..=128)
        } else {
            let a = Ipv4Addr::from_str(addr).map_err(|_| Reason::BadFormat)?;
            (Net::V4(a, 0), u128::from(a.to_bits()), 32, 8..=32)
        };
        if !range.contains(&len) {
            return Err(Reason::OutOfRange);
        }
        let len = u8::try_from(len).map_err(|_| Reason::OutOfRange)?;
        if bits & !mask(width, len) != 0 {
            return Err(Reason::HostBits);
        }
        let net = match net {
            Net::V4(a, _) => Net::V4(a, len),
            Net::V6(a, _) => Net::V6(a, len),
        };
        let cidr = Self(net);
        if cidr.to_string() != text {
            return Err(Reason::NotCanonical);
        }
        let reserved = match net {
            Net::V4(a, l) => RESERVED_V4
                .iter()
                .any(|&(r, rl)| overlaps(32, u128::from(a.to_bits()), l, u128::from(r), rl)),
            Net::V6(a, l) => RESERVED_V6
                .iter()
                .any(|&(r, rl)| overlaps(128, a.to_bits(), l, r, rl)),
        };
        if reserved {
            return Err(Reason::Reserved);
        }
        Ok(cidr)
    }

    /// `true` for an IPv6 network.
    #[must_use]
    pub const fn is_v6(&self) -> bool {
        matches!(self.0, Net::V6(..))
    }

    /// The value the Helper gives the vpnc-wrapper (task 025): IPv4 as its canonical text; IPv6
    /// fully expanded, 8 groups of 4 lowercase hex digits joined by `:`, then `/` and the prefix.
    #[must_use]
    pub fn env_value(&self) -> String {
        match self.0 {
            Net::V4(..) => self.to_string(),
            Net::V6(a, l) => {
                let groups: Vec<String> = a.segments().iter().map(|g| format!("{g:04x}")).collect();
                format!("{}/{l}", groups.join(":"))
            }
        }
    }
}

/// The canonical text (`<std Display of the address>/<prefix>`).
impl fmt::Display for Cidr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Net::V4(a, l) => write!(f, "{a}/{l}"),
            Net::V6(a, l) => write!(f, "{a}/{l}"),
        }
    }
}

impl fmt::Debug for Cidr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.is_v6() { "Cidr(v6)" } else { "Cidr(v4)" })
    }
}

/// Which traffic goes through the Tunnel (closed list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RoutingMode {
    /// Whatever the gateway pushes (plus `extra`).
    #[default]
    Server,
    /// Only the `include` networks (plus `extra`).
    Only,
}

impl RoutingMode {
    /// Every mode.
    pub const ALL: [Self; 2] = [Self::Server, Self::Only];

    /// The value as written in `profiles.toml`, on the wire and in `OCUI_ROUTING_MODE`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Server => "server",
            Self::Only => "only",
        }
    }
}

impl TryFrom<&str> for RoutingMode {
    type Error = FieldError;

    /// Exactly `server` or `only`; anything else is `routing.mode` / `NotInList`.
    fn try_from(value: &str) -> Result<Self, FieldError> {
        match value {
            "server" => Ok(Self::Server),
            "only" => Ok(Self::Only),
            _ => Err(FieldError::new(Field::RoutingMode, Reason::NotInList)),
        }
    }
}

/// Raw, unvalidated routing values (a form, `profiles.toml` or the wire). `Default` is `server`
/// mode with empty lists. `Debug` prints the mode and the two counts only.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct RoutingInput {
    /// `mode`; `None` is `server`.
    pub mode: Option<String>,
    /// `include`.
    pub include: Vec<String>,
    /// `extra`.
    pub extra: Vec<String>,
}

impl fmt::Debug for RoutingInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RoutingInput")
            .field("mode", &self.mode)
            .field("include", &self.include.len())
            .field("extra", &self.extra.len())
            .finish()
    }
}

/// A refused routing value: the field error and, for a refused entry, its index in its list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoutingError {
    /// The field and the reason.
    pub error: FieldError,
    /// The index of the refused entry in its list (`None` for the mode or a whole list).
    pub index: Option<usize>,
}

/// A Profile's validated routing (module docs).
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Routing {
    mode: RoutingMode,
    include: Vec<Cidr>,
    extra: Vec<Cidr>,
}

impl Routing {
    /// Validates `input`: the mode, then `include`, then `extra` (each: count, then each entry,
    /// then duplicates against every earlier entry of both lists), then the mode rules (`only`
    /// with no `include` → `routing.include` / `Empty`; `server` with an `include` →
    /// `routing.include` / `NotSupported`).
    ///
    /// # Errors
    ///
    /// The first refusal, with the entry's index when an entry was refused.
    pub fn check(input: &RoutingInput) -> Result<Self, RoutingError> {
        let whole = |field, reason| RoutingError {
            error: FieldError::new(field, reason),
            index: None,
        };
        let mode = input
            .mode
            .as_deref()
            .map_or(Ok(RoutingMode::Server), RoutingMode::try_from)
            .map_err(|error| RoutingError { error, index: None })?;
        let mut seen = HashSet::new();
        let mut list = |field: Field, raw: &[String]| -> Result<Vec<Cidr>, RoutingError> {
            if raw.len() > MAX_ROUTES {
                return Err(whole(field, Reason::TooMany));
            }
            raw.iter()
                .enumerate()
                .map(|(i, text)| {
                    let at = |reason| RoutingError {
                        error: FieldError::new(field, reason),
                        index: Some(i),
                    };
                    let c = Cidr::parse(text).map_err(at)?;
                    if seen.insert(c) {
                        Ok(c)
                    } else {
                        Err(at(Reason::Duplicate))
                    }
                })
                .collect()
        };
        let include = list(Field::RoutingInclude, &input.include)?;
        let extra = list(Field::RoutingExtra, &input.extra)?;
        match (mode, include.is_empty()) {
            (RoutingMode::Only, true) => return Err(whole(Field::RoutingInclude, Reason::Empty)),
            (RoutingMode::Server, false) => {
                return Err(whole(Field::RoutingInclude, Reason::NotSupported));
            }
            (RoutingMode::Only, false) | (RoutingMode::Server, true) => {}
        }
        Ok(Self {
            mode,
            include,
            extra,
        })
    }

    /// [`Routing::check`] without the entry index.
    ///
    /// # Errors
    ///
    /// The [`FieldError`] of the first refusal.
    pub fn parse(input: &RoutingInput) -> Result<Self, FieldError> {
        Self::check(input).map_err(|e| e.error)
    }

    /// The mode.
    #[must_use]
    pub const fn mode(&self) -> RoutingMode {
        self.mode
    }

    /// The `include` networks (empty in `server` mode).
    #[must_use]
    pub fn include(&self) -> &[Cidr] {
        &self.include
    }

    /// The `extra` networks.
    #[must_use]
    pub fn extra(&self) -> &[Cidr] {
        &self.extra
    }

    /// The routing back as raw input (canonical texts).
    #[must_use]
    pub fn to_input(&self) -> RoutingInput {
        RoutingInput {
            mode: Some(self.mode.as_str().to_owned()),
            include: self.include.iter().map(ToString::to_string).collect(),
            extra: self.extra.iter().map(ToString::to_string).collect(),
        }
    }
}

impl fmt::Debug for Routing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Routing")
            .field("mode", &self.mode)
            .field("include", &self.include.len())
            .field("extra", &self.extra.len())
            .finish()
    }
}

#[cfg(test)]
#[path = "routing_tests.rs"]
mod tests;
