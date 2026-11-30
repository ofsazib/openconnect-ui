//! The pf rule builder (Guard 1, by construction): [`build`] is the only constructor of
//! [`Rules`], and it writes fixed `&'static str` templates plus the `Display` of typed
//! addresses, prefix lengths (`u8`) and the port (`u16`) only.
//!
//! The rule list, in order (closed list):
//! 1. `pass quick on lo0 all`
//! 2. `pass quick on { utun0 … utun63 } all`
//! 3. per gateway: TCP out to it on the Profile's port; UDP out to it on any port (DTLS)
//! 4. DHCP: out UDP 68 → `255.255.255.255` port 67 only, and in UDP 67 → 68 (no state);
//!    4b. `ICMPv6` router and neighbour solicitation and advertisement at link scope;
//!    4c. `DHCPv6`: out UDP `fe80::/10` port 546 → `ff02::1:2` port 547 only, and in UDP
//!    `fe80::/10` port 547 → `fe80::/10` port 546 (no state). No DHCP line passes a packet out
//!    to a unicast address: a unicast DHCP renewal passes only through a line-5 subnet rule.
//! 5. with `allow_lan`: per local subnet (private or link-local only, see `addr`)
//!    `pass out … to <net>` and `pass in … from <net>`, then multicast `224.0.0.0/4` and
//!    `ff02::/16` both ways
//! 6. `block drop quick all`
//!
//! Safe mode (a tampered or unreadable state file) has lines 1, 2, 4, 4b, 4c and 6 only.

use std::fmt::Write as _;
use std::net::IpAddr;

use super::UTUN_COUNT;
use super::addr::{GatewaySet, LanNet};

/// What the rules are built from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleInput {
    /// Block all but loopback, the Tunnel interfaces, DHCP, NDP and `DHCPv6`.
    Safe,
    /// The kill switch of one Profile.
    Armed {
        /// The resolved gateway addresses.
        gateways: GatewaySet,
        /// The Profile's port.
        port: u16,
        /// `Some(nets)` with `allow_lan` (the local subnets, maybe none), `None` without.
        lan: Option<Vec<LanNet>>,
    },
}

/// A rule text built by [`build`]; nothing else makes one.
#[derive(Clone, PartialEq, Eq)]
pub struct Rules(String);

impl Rules {
    /// The text pfctl reads on stdin.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Rules {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Rules(lines={})", self.0.lines().count())
    }
}

const NDP_TYPES: &str = "icmp6-type { routersol routeradv neighbrsol neighbradv } no state";

/// DHCP client → server by broadcast only; server → client inbound only, creating no state.
const DHCP4: &str = "pass out quick inet proto udp from any port 68 to 255.255.255.255 port 67 no state\n\
pass in quick inet proto udp from any port 67 to any port 68 no state\n";

/// `DHCPv6` client → All DHCP Relay Agents and Servers (link scope) only; replies inbound only,
/// link-local to link-local, creating no state.
const DHCP6: &str = "pass out quick inet6 proto udp from fe80::/10 port 546 to ff02::1:2 port 547 no state\n\
pass in quick inet6 proto udp from fe80::/10 port 547 to fe80::/10 port 546 no state\n";

fn af(addr: IpAddr) -> &'static str {
    if addr.is_ipv4() { "inet" } else { "inet6" }
}

/// Builds the rule text for `input` (see the module docs for the closed list).
#[must_use]
pub fn build(input: &RuleInput) -> Rules {
    let mut out = String::with_capacity(2048);
    out.push_str("pass quick on lo0 all\n");
    out.push_str("pass quick on {");
    for n in 0..UTUN_COUNT {
        let _ = write!(out, " utun{n}");
    }
    out.push_str(" } all\n");
    if let RuleInput::Armed { gateways, port, .. } = input {
        for g in gateways.as_slice() {
            let a = g.addr();
            let f = af(a);
            let _ = writeln!(
                out,
                "pass out quick {f} proto tcp from any to {a} port {port} keep state"
            );
            let _ = writeln!(
                out,
                "pass out quick {f} proto udp from any to {a} keep state"
            );
        }
    }
    out.push_str(DHCP4);
    let _ = writeln!(
        out,
        "pass quick inet6 proto icmp6 from fe80::/10 to any {NDP_TYPES}"
    );
    let _ = writeln!(
        out,
        "pass quick inet6 proto icmp6 from any to {{ fe80::/10 ff02::/16 }} {NDP_TYPES}"
    );
    out.push_str(DHCP6);
    if let RuleInput::Armed {
        lan: Some(nets), ..
    } = input
    {
        for n in nets {
            let (a, p) = (n.addr(), n.prefix());
            let f = af(a);
            let _ = writeln!(out, "pass out quick {f} from any to {a}/{p} keep state");
            let _ = writeln!(out, "pass in quick {f} from {a}/{p} to any keep state");
        }
        out.push_str("pass out quick inet from any to 224.0.0.0/4 keep state\n");
        out.push_str("pass in quick inet from any to 224.0.0.0/4 keep state\n");
        out.push_str("pass out quick inet6 from any to ff02::/16 keep state\n");
        out.push_str("pass in quick inet6 from any to ff02::/16 keep state\n");
    }
    out.push_str("block drop quick all\n");
    Rules(out)
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use super::{RuleInput, build};
    use crate::killswitch::addr::{GatewaySet, LanNet};

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn utun_line() -> String {
        let names: Vec<String> = (0..64).map(|n| format!("utun{n}")).collect();
        format!("pass quick on {{ {} }} all\n", names.join(" "))
    }

    const HEAD: &str = "pass quick on lo0 all\n";
    const DHCP_NDP: &str = "pass out quick inet proto udp from any port 68 to 255.255.255.255 port 67 no state\n\
pass in quick inet proto udp from any port 67 to any port 68 no state\n\
pass quick inet6 proto icmp6 from fe80::/10 to any icmp6-type { routersol routeradv neighbrsol neighbradv } no state\n\
pass quick inet6 proto icmp6 from any to { fe80::/10 ff02::/16 } icmp6-type { routersol routeradv neighbrsol neighbradv } no state\n\
pass out quick inet6 proto udp from fe80::/10 port 546 to ff02::1:2 port 547 no state\n\
pass in quick inet6 proto udp from fe80::/10 port 547 to fe80::/10 port 546 no state\n";
    const MCAST: &str = "pass out quick inet from any to 224.0.0.0/4 keep state\n\
pass in quick inet from any to 224.0.0.0/4 keep state\n\
pass out quick inet6 from any to ff02::/16 keep state\n\
pass in quick inet6 from any to ff02::/16 keep state\n";
    const BLOCK: &str = "block drop quick all\n";

    fn armed(gws: &[&str], port: u16, lan: Option<Vec<LanNet>>) -> RuleInput {
        RuleInput::Armed {
            gateways: GatewaySet::from_resolved(gws.iter().map(|g| ip(g))).unwrap(),
            port,
            lan,
        }
    }

    /// T1: the exact text for each input combination.
    #[test]
    fn golden_each_input() {
        let utun = utun_line();
        let v4_443 = "pass out quick inet proto tcp from any to 203.0.113.7 port 443 keep state\n\
pass out quick inet proto udp from any to 203.0.113.7 keep state\n";
        let alt_v4 = "pass out quick inet proto tcp from any to 203.0.113.7 port 8443 keep state\n\
pass out quick inet proto udp from any to 203.0.113.7 keep state\n";
        let alt_v6 = "pass out quick inet6 proto tcp from any to 2001:db8::7 port 8443 keep state\n\
pass out quick inet6 proto udp from any to 2001:db8::7 keep state\n";
        let lan_v4 = LanNet::from_iface(ip("192.168.1.37"), ip("255.255.255.0")).unwrap();
        let lan_v6 = LanNet::from_iface(ip("fd00::5"), ip("ffff:ffff:ffff:ffff::")).unwrap();
        let lan_text = "pass out quick inet from any to 192.168.1.0/24 keep state\n\
pass in quick inet from 192.168.1.0/24 to any keep state\n\
pass out quick inet6 from any to fd00::/64 keep state\n\
pass in quick inet6 from fd00::/64 to any keep state\n";
        let rows: Vec<(RuleInput, String)> = vec![
            (
                armed(&["203.0.113.7"], 443, None),
                format!("{HEAD}{utun}{v4_443}{DHCP_NDP}{BLOCK}"),
            ),
            (
                armed(&["203.0.113.7", "2001:db8::7"], 8443, None),
                format!("{HEAD}{utun}{alt_v4}{alt_v6}{DHCP_NDP}{BLOCK}"),
            ),
            (
                armed(&["203.0.113.7"], 443, Some(vec![lan_v4, lan_v6])),
                format!("{HEAD}{utun}{v4_443}{DHCP_NDP}{lan_text}{MCAST}{BLOCK}"),
            ),
            (
                armed(&["203.0.113.7"], 443, Some(vec![])),
                format!("{HEAD}{utun}{v4_443}{DHCP_NDP}{MCAST}{BLOCK}"),
            ),
            (RuleInput::Safe, format!("{HEAD}{utun}{DHCP_NDP}{BLOCK}")),
        ];
        for (input, want) in rows {
            let got = build(&input);
            assert_eq!(got.as_str(), want, "{input:?}");
            let text = got.as_str();
            let ndp = text.find("neighbrsol").unwrap();
            let dhcp6 = text.find("port 546").unwrap();
            let block = text.find(BLOCK).unwrap();
            assert!(ndp < block && dhcp6 < block);
            assert!(text.ends_with(BLOCK));
        }
    }

    /// T1 / §8: every resolved address reaches the rules.
    #[test]
    fn three_resolved_addresses_all_reach_the_rules() {
        let r = build(&armed(
            &["203.0.113.7", "203.0.113.8", "2001:db8::9"],
            443,
            None,
        ));
        for a in ["203.0.113.7", "203.0.113.8", "2001:db8::9"] {
            assert_eq!(r.as_str().matches(&format!(" to {a} ")).count(), 2, "{a}");
        }
    }

    /// T1 (sec F2): in every input, each DHCP / `DHCPv6` line is directional and keeps no
    /// state; an outbound one passes only to `255.255.255.255` port 67 or `ff02::1:2` port 547,
    /// never to `any`.
    #[test]
    fn dhcp_lines_never_pass_out_to_any() {
        let lan = LanNet::from_iface(ip("192.168.1.37"), ip("255.255.255.0")).unwrap();
        let inputs = [
            RuleInput::Safe,
            armed(&["203.0.113.7"], 443, None),
            armed(&["203.0.113.7", "2001:db8::7"], 443, Some(vec![lan])),
            armed(&["203.0.113.7"], 443, Some(vec![])),
        ];
        let ports = ["port 67", "port 68", "port 546", "port 547"];
        for input in inputs {
            let r = build(&input);
            let dhcp: Vec<&str> = r
                .as_str()
                .lines()
                .filter(|l| ports.iter().any(|p| l.contains(p)))
                .collect();
            assert_eq!(dhcp.len(), 4, "{input:?}");
            for line in dhcp {
                assert!(
                    line.starts_with("pass out ") || line.starts_with("pass in "),
                    "{line}"
                );
                assert!(line.ends_with(" no state"), "{line}");
                if line.starts_with("pass out ") {
                    assert!(!line.contains(" to any"), "{line}");
                    assert!(
                        line.contains(" to 255.255.255.255 port 67 ")
                            || line.contains(" to ff02::1:2 port 547 "),
                        "{line}"
                    );
                }
            }
        }
    }

    /// P3: no LAN rule passes all egress (`pass out … from <lan>`).
    #[test]
    fn lan_rules_never_pass_out_from_the_lan() {
        let lan = LanNet::from_iface(ip("192.168.1.37"), ip("255.255.255.0")).unwrap();
        let r = build(&armed(&["203.0.113.7"], 443, Some(vec![lan])));
        let dhcp6_out = super::DHCP6.lines().next().unwrap();
        for line in r.as_str().lines().filter(|l| l.starts_with("pass out")) {
            assert!(line.contains("from any") || line == dhcp6_out, "{line}");
            assert!(!line.contains("from 192.168.1.0/24"), "{line}");
        }
    }

    #[test]
    fn debug_prints_line_count_only() {
        let r = build(&armed(&["203.0.113.7"], 443, None));
        assert_eq!(format!("{r:?}"), "Rules(lines=11)");
    }
}
