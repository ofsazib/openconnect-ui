//! Typed addresses the rules are built from (Guard 1, by construction): [`Gateway`] and
//! [`LanNet`] have private fields and one checked constructor each, and [`ArmHost`] is a
//! validated server host. No rule text is ever built from a string.
//!
//! Gateway allow-list (closed): after an IPv4-mapped IPv6 address is turned into its IPv4
//! address, an IPv4 address that is not unspecified, broadcast or multicast, or an IPv6
//! address that is not unspecified or multicast. LAN allow-list (closed): a network whose
//! netmask is contiguous and that lies wholly inside one of [`LAN_RANGES_V4`] (`10.0.0.0/8`,
//! `172.16.0.0/12`, `192.168.0.0/16`, `169.254.0.0/16`) or [`LAN_RANGES_V6`] (`fe80::/10`,
//! `fc00::/7`, prefix 16 or longer); every other network is refused, a public-address LAN
//! included. The host bits are cleared.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use super::{MAX_GATEWAYS, MAX_LAN_NETS};
use crate::profile::dns_host;

/// Why an address was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AddrRefusal {
    /// A gateway address outside the gateway allow-list.
    #[error("gateway address refused")]
    Gateway,
    /// No gateway address left after the allow-list.
    #[error("no usable gateway address")]
    NoGateway,
    /// A local subnet outside the LAN allow-list.
    #[error("local subnet refused")]
    LanNet,
}

/// One allowed gateway address (see the module docs).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Gateway(IpAddr);

impl Gateway {
    /// Checks `addr` against the gateway allow-list.
    ///
    /// # Errors
    /// [`AddrRefusal::Gateway`] for every address outside it.
    pub fn new(addr: IpAddr) -> Result<Self, AddrRefusal> {
        let addr = match addr {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4),
            v4 @ IpAddr::V4(_) => v4,
        };
        match addr {
            IpAddr::V4(a) if !a.is_unspecified() && !a.is_broadcast() && !a.is_multicast() => {
                Ok(Self(addr))
            }
            IpAddr::V6(a) if !a.is_unspecified() && !a.is_multicast() => Ok(Self(addr)),
            _ => Err(AddrRefusal::Gateway),
        }
    }

    /// The address.
    #[must_use]
    pub const fn addr(self) -> IpAddr {
        self.0
    }
}

impl fmt::Debug for Gateway {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let family = if self.0.is_ipv4() { "v4" } else { "v6" };
        write!(f, "Gateway({family})")
    }
}

/// 1 to [`MAX_GATEWAYS`] distinct gateways, in resolver order.
#[derive(Clone, PartialEq, Eq)]
pub struct GatewaySet(Vec<Gateway>);

impl GatewaySet {
    /// The allowed, de-duplicated addresses of `resolved`, in order, capped at
    /// [`MAX_GATEWAYS`]; refused ones are skipped (one `gateway_refused` warning with the
    /// count).
    ///
    /// # Errors
    /// [`AddrRefusal::NoGateway`] when none is left.
    pub fn from_resolved(resolved: impl IntoIterator<Item = IpAddr>) -> Result<Self, AddrRefusal> {
        let mut out: Vec<Gateway> = Vec::new();
        let mut refused = 0_usize;
        for addr in resolved {
            match Gateway::new(addr) {
                Ok(g) if !out.contains(&g) && out.len() < MAX_GATEWAYS => out.push(g),
                Ok(_) => {}
                Err(_) => refused += 1,
            }
        }
        if refused > 0 {
            tracing::warn!(event = "gateway_refused", count = refused);
        }
        if out.is_empty() {
            return Err(AddrRefusal::NoGateway);
        }
        Ok(Self(out))
    }

    /// A stored list (the state file): every address allowed, unchanged by
    /// [`Gateway::new`], distinct, 1 to [`MAX_GATEWAYS`] of them.
    ///
    /// # Errors
    /// [`AddrRefusal::Gateway`] for any other list.
    pub fn from_stored(addrs: &[IpAddr]) -> Result<Self, AddrRefusal> {
        if addrs.is_empty() || addrs.len() > MAX_GATEWAYS {
            return Err(AddrRefusal::Gateway);
        }
        let mut out: Vec<Gateway> = Vec::with_capacity(addrs.len());
        for &a in addrs {
            let g = Gateway::new(a)?;
            if g.addr() != a || out.contains(&g) {
                return Err(AddrRefusal::Gateway);
            }
            out.push(g);
        }
        Ok(Self(out))
    }

    /// The gateways, in order.
    #[must_use]
    pub fn as_slice(&self) -> &[Gateway] {
        &self.0
    }

    /// The first gateway (the one openconnect's `--resolve` gets).
    #[must_use]
    pub fn first(&self) -> Gateway {
        self.0[0]
    }
}

impl fmt::Debug for GatewaySet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GatewaySet(len={})", self.0.len())
    }
}

/// One allowed local subnet (see the module docs).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct LanNet {
    addr: IpAddr,
    prefix: u8,
}

impl LanNet {
    /// The network of an interface address and its netmask, checked against the LAN
    /// allow-list.
    ///
    /// # Errors
    /// [`AddrRefusal::LanNet`] for a family mismatch, a non-contiguous mask or a network
    /// outside the allow-list.
    pub fn from_iface(addr: IpAddr, netmask: IpAddr) -> Result<Self, AddrRefusal> {
        match (addr, netmask) {
            (IpAddr::V4(a), IpAddr::V4(m)) => {
                let mask = u32::from(m);
                let prefix = contiguous_prefix_u32(mask).ok_or(AddrRefusal::LanNet)?;
                let net = u32::from(a) & mask;
                let inside = LAN_RANGES_V4.iter().any(|&(base, len)| {
                    prefix >= len && net & prefix_mask_u32(len) == u32::from(base)
                });
                if !inside {
                    return Err(AddrRefusal::LanNet);
                }
                Ok(Self {
                    addr: IpAddr::V4(Ipv4Addr::from(net)),
                    prefix,
                })
            }
            (IpAddr::V6(a), IpAddr::V6(m)) => {
                let mask = u128::from(m);
                let prefix = contiguous_prefix_u128(mask).ok_or(AddrRefusal::LanNet)?;
                let net = u128::from(a) & mask;
                let inside = LAN_RANGES_V6.iter().any(|&(base, len)| {
                    prefix >= len && net & prefix_mask_u128(len) == u128::from(base)
                });
                if prefix < MIN_LAN_PREFIX_V6 || !inside {
                    return Err(AddrRefusal::LanNet);
                }
                Ok(Self {
                    addr: IpAddr::V6(Ipv6Addr::from(net)),
                    prefix,
                })
            }
            _ => Err(AddrRefusal::LanNet),
        }
    }

    /// The network address (host bits cleared).
    #[must_use]
    pub const fn addr(self) -> IpAddr {
        self.addr
    }

    /// The prefix length.
    #[must_use]
    pub const fn prefix(self) -> u8 {
        self.prefix
    }
}

impl fmt::Debug for LanNet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let family = if self.addr.is_ipv4() { "v4" } else { "v6" };
        write!(f, "LanNet({family}/{})", self.prefix)
    }
}

/// The IPv4 ranges a local subnet must lie inside (closed list): RFC 1918 and link-local.
pub const LAN_RANGES_V4: [(Ipv4Addr, u8); 4] = [
    (Ipv4Addr::new(10, 0, 0, 0), 8),
    (Ipv4Addr::new(172, 16, 0, 0), 12),
    (Ipv4Addr::new(192, 168, 0, 0), 16),
    (Ipv4Addr::new(169, 254, 0, 0), 16),
];

/// The IPv6 ranges a local subnet must lie inside (closed list): link-local and unique local.
pub const LAN_RANGES_V6: [(Ipv6Addr, u8); 2] = [
    (Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 0), 10),
    (Ipv6Addr::new(0xfc00, 0, 0, 0, 0, 0, 0, 0), 7),
];

/// The shortest IPv6 local-subnet prefix allowed.
const MIN_LAN_PREFIX_V6: u8 = 16;

/// The mask of a `len`-bit prefix (`len` ≤ 32).
const fn prefix_mask_u32(len: u8) -> u32 {
    if len == 0 { 0 } else { u32::MAX << (32 - len) }
}

/// The mask of a `len`-bit prefix (`len` ≤ 128).
const fn prefix_mask_u128(len: u8) -> u128 {
    if len == 0 {
        0
    } else {
        u128::MAX << (128 - len)
    }
}

/// The prefix length of a contiguous mask, `None` for a mask with a gap.
fn contiguous_prefix_u32(mask: u32) -> Option<u8> {
    let ones = mask.leading_ones();
    (mask.checked_shl(ones).unwrap_or(0) == 0)
        .then(|| u8::try_from(ones).ok())
        .flatten()
}

fn contiguous_prefix_u128(mask: u128) -> Option<u8> {
    let ones = mask.leading_ones();
    (mask.checked_shl(ones).unwrap_or(0) == 0)
        .then(|| u8::try_from(ones).ok())
        .flatten()
}

/// The allowed, distinct subnets of `ifaces` (address, netmask) in order, capped at
/// [`MAX_LAN_NETS`]. A refused subnet is skipped alone with one `lan_net_refused` warning that
/// carries its prefix length only (no address).
#[must_use]
pub fn lan_set(ifaces: impl IntoIterator<Item = (IpAddr, IpAddr)>) -> Vec<LanNet> {
    let mut out: Vec<LanNet> = Vec::new();
    for (addr, mask) in ifaces {
        match LanNet::from_iface(addr, mask) {
            Ok(n) if !out.contains(&n) && out.len() < MAX_LAN_NETS => out.push(n),
            Ok(_) => {}
            Err(_) => {
                let prefix = match mask {
                    IpAddr::V4(m) => u32::from(m).leading_ones(),
                    IpAddr::V6(m) => u128::from(m).leading_ones(),
                };
                tracing::warn!(event = "lan_net_refused", prefix);
            }
        }
    }
    out
}

/// The server host a kill switch is armed for: a DNS name of the server-URL host grammar, or
/// an IP address. The name reaches only the resolver and openconnect's `--resolve`, never the
/// rules or pfctl's argv. `Debug` redacts it.
#[derive(Clone, PartialEq, Eq)]
pub enum ArmHost {
    /// A DNS name (lower-case ASCII, as the server URL stores it).
    Name(String),
    /// An IP literal.
    Ip(IpAddr),
}

impl ArmHost {
    /// Parses a stored host: an IP address (IPv6 without brackets) or a DNS name that the
    /// server-URL host grammar keeps unchanged. `None` for every other text.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        if let Ok(ip) = text.parse::<IpAddr>() {
            return Some(Self::Ip(ip));
        }
        dns_host(text).map(Self::Name)
    }

    /// The stored text (IPv6 without brackets).
    #[must_use]
    pub fn to_text(&self) -> String {
        match self {
            Self::Name(n) => n.clone(),
            Self::Ip(ip) => ip.to_string(),
        }
    }
}

impl fmt::Debug for ArmHost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name(_) => f.write_str("ArmHost::Name(<redacted>)"),
            Self::Ip(_) => f.write_str("ArmHost::Ip(<redacted>)"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use super::{AddrRefusal, ArmHost, Gateway, GatewaySet, LanNet, lan_set};
    use ocui_test_support::capture_logs;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    /// T2: the gateway allow-list, both sides.
    #[test]
    fn gateway_allow_list() {
        for bad in [
            "0.0.0.0",
            "::",
            "::ffff:0.0.0.0",
            "255.255.255.255",
            "::ffff:255.255.255.255",
            "224.0.0.1",
            "239.255.255.250",
            "::ffff:224.0.0.1",
            "ff02::1",
        ] {
            assert_eq!(Gateway::new(ip(bad)), Err(AddrRefusal::Gateway), "{bad}");
        }
        for good in ["203.0.113.7", "10.0.0.1", "2001:db8::7"] {
            assert_eq!(Gateway::new(ip(good)).unwrap().addr(), ip(good), "{good}");
        }
        assert_eq!(
            Gateway::new(ip("::ffff:203.0.113.7")).unwrap().addr(),
            ip("203.0.113.7")
        );
    }

    /// T3: de-dup, cap at 16, all refused → `NoGateway`.
    #[test]
    fn gateway_set_caps_and_dedups() {
        let many = |n: u32| (0..n).map(|i| IpAddr::from(std::net::Ipv4Addr::from(0x0a00_0001 + i)));
        let set = GatewaySet::from_resolved(many(64)).unwrap();
        assert_eq!(set.as_slice().len(), 16);
        assert_eq!(set.first().addr(), ip("10.0.0.1"));
        assert_eq!(set.as_slice()[15].addr(), ip("10.0.0.16"));
        assert_eq!(
            GatewaySet::from_resolved(many(17))
                .unwrap()
                .as_slice()
                .len(),
            16
        );
        assert_eq!(
            GatewaySet::from_resolved(many(16))
                .unwrap()
                .as_slice()
                .len(),
            16
        );
        assert_eq!(
            GatewaySet::from_resolved(many(1)).unwrap().as_slice().len(),
            1
        );
        let dup =
            GatewaySet::from_resolved([ip("10.0.0.1"), ip("10.0.0.2"), ip("10.0.0.1")]).unwrap();
        assert_eq!(dup.as_slice().len(), 2);
        assert_eq!(
            GatewaySet::from_resolved([ip("0.0.0.0"), ip("::")]),
            Err(AddrRefusal::NoGateway)
        );
        assert_eq!(GatewaySet::from_resolved([]), Err(AddrRefusal::NoGateway));
        let mixed = GatewaySet::from_resolved([ip("0.0.0.0"), ip("10.0.0.9")]).unwrap();
        assert_eq!(mixed.as_slice().len(), 1);
    }

    #[test]
    fn gateway_set_from_stored_is_strict() {
        assert!(GatewaySet::from_stored(&[ip("10.0.0.1"), ip("2001:db8::1")]).is_ok());
        let seventeen: Vec<IpAddr> = (0..17u32)
            .map(|i| IpAddr::from(std::net::Ipv4Addr::from(0x0a00_0001 + i)))
            .collect();
        assert!(GatewaySet::from_stored(&seventeen[..16]).is_ok());
        for bad in [
            vec![],
            seventeen,
            vec![ip("0.0.0.0")],
            vec![ip("::ffff:10.0.0.1")],
            vec![ip("10.0.0.1"), ip("10.0.0.1")],
        ] {
            assert!(GatewaySet::from_stored(&bad).is_err(), "{bad:?}");
        }
    }

    /// T4 (sec F1): the LAN allow-list, both sides: only networks wholly inside the closed
    /// private / link-local ranges pass; the reviewer's public shapes and every range edge are
    /// refused.
    #[test]
    fn lan_net_allow_list() {
        let net = |a: &str, m: &str| LanNet::from_iface(ip(a), ip(m));
        for (a, m) in [
            // reviewer probes (public LANs)
            ("8.8.4.4", "255.0.0.0"),
            ("17.1.2.3", "255.0.0.0"),
            ("1.1.1.2", "255.255.255.0"),
            ("2001:4860::5", "ffff::"),
            ("2a00:1450::1", "ffff:ffff::"),
            ("::ffff:1.2.3.4", "ffff::"),
            // IPv4 range edges and other classes
            ("0.0.0.0", "0.0.0.0"),
            ("10.0.0.0", "254.0.0.0"),
            ("11.0.0.1", "255.0.0.0"),
            ("9.255.255.255", "255.0.0.0"),
            ("172.15.255.1", "255.255.255.0"),
            ("172.32.0.1", "255.255.255.0"),
            ("172.16.0.1", "255.224.0.0"),
            ("192.169.0.1", "255.255.255.0"),
            ("192.167.255.1", "255.255.255.0"),
            ("192.168.0.1", "255.254.0.0"),
            ("169.255.0.1", "255.255.255.0"),
            ("169.254.0.1", "255.254.0.0"),
            ("100.64.0.1", "255.192.0.0"),
            ("127.0.0.1", "255.0.0.0"),
            ("203.0.113.7", "255.255.255.255"),
            ("224.0.0.5", "255.255.255.0"),
            ("255.255.255.255", "255.255.255.255"),
            ("10.0.0.1", "255.0.255.0"),
            ("10.0.0.1", "ffff:ffff::"),
            // IPv6 range edges and other classes
            ("::", "::"),
            ("::1", "ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff"),
            ("2001::", "fffe::"),
            ("2001:db8::5", "ffff::"),
            ("2001:db8::1", "ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff"),
            ("64:ff9b::1", "ffff:ffff:ffff:ffff:ffff:ffff::"),
            ("fec0::1", "ffff:ffff:ffff:ffff::"),
            ("fe00::1", "ffff:ffff:ffff:ffff::"),
            ("fbff::1", "ffff:ffff:ffff:ffff::"),
            ("fd00::1", "fffe::"),
            ("fe80::1", "ffc0::"),
            ("ff02::1", "ffff:ffff:ffff:ffff::"),
            ("fd00::1", "ffff:ff00:ffff::"),
            ("fe80::1", "255.255.255.0"),
        ] {
            assert_eq!(net(a, m), Err(AddrRefusal::LanNet), "{a}/{m}");
        }
        for (a, m, want, prefix) in [
            ("10.1.2.3", "255.0.0.0", "10.0.0.0", 8),
            ("10.255.255.254", "255.255.255.252", "10.255.255.252", 30),
            ("172.16.0.1", "255.240.0.0", "172.16.0.0", 12),
            ("172.31.255.1", "255.255.255.0", "172.31.255.0", 24),
            ("192.168.1.37", "255.255.0.0", "192.168.0.0", 16),
            ("192.168.1.37", "255.255.255.0", "192.168.1.0", 24),
            ("192.168.1.37", "255.255.255.255", "192.168.1.37", 32),
            ("169.254.7.9", "255.255.0.0", "169.254.0.0", 16),
            ("fe80::1", "ffff:ffff:ffff:ffff::", "fe80::", 64),
            ("febf::1", "ffff:ffff:ffff:ffff::", "febf::", 64),
            ("fc00::1", "ffff:ffff:ffff:ffff::", "fc00::", 64),
            ("fdff::1", "ffff::", "fdff::", 16),
            (
                "fd12:3456::1",
                "ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
                "fd12:3456::1",
                128,
            ),
        ] {
            let ok = net(a, m).unwrap_or_else(|e| panic!("{a}/{m}: {e}"));
            assert_eq!((ok.addr(), ok.prefix()), (ip(want), prefix), "{a}/{m}");
        }
    }

    /// T4 (sec F1): the reviewer's public shapes reach no rule through `lan_set`.
    #[test]
    fn lan_set_drops_public_networks() {
        let out = lan_set([
            (ip("8.8.4.4"), ip("255.0.0.0")),
            (ip("2001:4860::5"), ip("ffff::")),
            (ip("::ffff:1.2.3.4"), ip("ffff::")),
            (ip("192.168.1.5"), ip("255.255.255.0")),
        ]);
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].addr(), out[0].prefix()), (ip("192.168.1.0"), 24));
    }

    #[test]
    fn lan_set_caps_and_skips_a_refused_net_alone() {
        let nets: Vec<(IpAddr, IpAddr)> = (0..17u8)
            .map(|i| (ip(&format!("10.{i}.0.1")), ip("255.255.0.0")))
            .collect();
        assert_eq!(lan_set(nets).len(), 16);
        let cap = capture_logs();
        let out = lan_set([
            (ip("0.0.0.0"), ip("0.0.0.0")),
            (ip("192.168.1.37"), ip("255.255.255.0")),
            (ip("192.168.1.38"), ip("255.255.255.0")),
        ]);
        let logs = cap.text();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].addr(), ip("192.168.1.0"));
        assert_eq!(logs.matches("lan_net_refused").count(), 1, "{logs}");
        assert!(logs.contains("prefix=0"), "{logs}");
        assert!(!logs.contains("0.0.0.0"), "{logs}");
    }

    #[test]
    fn arm_host_parse_is_the_server_url_host_grammar() {
        assert_eq!(
            ArmHost::parse("vpn.example.com"),
            Some(ArmHost::Name("vpn.example.com".into()))
        );
        assert_eq!(
            ArmHost::parse("203.0.113.7"),
            Some(ArmHost::Ip(ip("203.0.113.7")))
        );
        assert_eq!(
            ArmHost::parse("2001:db8::7"),
            Some(ArmHost::Ip(ip("2001:db8::7")))
        );
        for bad in [
            "",
            "a;b",
            "a b",
            "{x}",
            "pass all",
            "VPN.example.com",
            "[2001:db8::7]",
            "-a.com",
            "a..b",
            "1.2.3",
            "vpn.example.com:443",
        ] {
            assert_eq!(ArmHost::parse(bad), None, "{bad}");
        }
        let dbg = format!("{:?}", ArmHost::parse("secret.example.com").unwrap());
        assert!(!dbg.contains("secret"), "{dbg}");
    }

    #[test]
    fn debug_prints_family_and_counts_only() {
        let g = Gateway::new(ip("203.0.113.7")).unwrap();
        assert_eq!(format!("{g:?}"), "Gateway(v4)");
        let s = GatewaySet::from_resolved([ip("203.0.113.7")]).unwrap();
        assert_eq!(format!("{s:?}"), "GatewaySet(len=1)");
        let n = LanNet::from_iface(ip("192.168.1.3"), ip("255.255.255.0")).unwrap();
        assert_eq!(format!("{n:?}"), "LanNet(v4/24)");
    }
}
