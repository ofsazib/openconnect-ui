//! The local subnets for `allow_lan` (task 032): `getifaddrs`, keeping interfaces that are up,
//! not loopback and not named `utun…`, each address with its netmask. The core's
//! `killswitch::addr::lan_set` checks them.

use std::net::IpAddr;

use nix::ifaddrs::getifaddrs;
use nix::net::if_::InterfaceFlags;

/// The (address, netmask) pairs of the up, non-loopback, non-tunnel interfaces; empty when
/// `getifaddrs` fails.
pub(crate) fn lan_ifaces() -> Vec<(IpAddr, IpAddr)> {
    let Ok(addrs) = getifaddrs() else {
        return Vec::new();
    };
    addrs
        .filter(|a| {
            a.flags.contains(InterfaceFlags::IFF_UP)
                && !a.flags.contains(InterfaceFlags::IFF_LOOPBACK)
                && !a.interface_name.starts_with("utun")
        })
        .filter_map(|a| Some((ip_of(a.address.as_ref()?)?, ip_of(a.netmask.as_ref()?)?)))
        .collect()
}

fn ip_of(s: &nix::sys::socket::SockaddrStorage) -> Option<IpAddr> {
    if let Some(v4) = s.as_sockaddr_in() {
        return Some(IpAddr::V4(v4.ip()));
    }
    s.as_sockaddr_in6().map(|v6| IpAddr::V6(v6.ip()))
}
