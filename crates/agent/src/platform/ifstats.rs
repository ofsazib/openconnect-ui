//! The interface counter reader (task 027): [`MacInterfaceTable`] implements
//! `ocui_core::traffic::InterfaceTable` with one `getifaddrs` call.
//!
//! One of the four modules of the workspace that allow `unsafe` (ADR 0009; the others are
//! `login_item`, ADR 0006, `power`, ADR 0007, and `wifi`, ADR 0010): `getifaddrs` / `freeifaddrs` are C calls and
//! the list they return is raw pointers. Each `unsafe` block makes one such call or one read
//! through a pointer of that list. The list is freed by a drop guard on every path.
//!
//! Each entry's `ifa_name` is read as a C string; an `AF_INET` / `AF_INET6` `ifa_addr` becomes
//! an address of that interface, and an `AF_LINK` entry's `ifa_data` is a `struct if_data`
//! whose 32-bit `ifi_ibytes` / `ifi_obytes` are its counters. Entries are merged by name.
//! Every interface is returned: the choice of the Tunnel's interface is core's
//! `traffic::find_sample`.

use std::ffi::CStr;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use ocui_core::traffic::{IfEntry, IfError, InterfaceTable, RawCounters};

/// The `getifaddrs` reader.
#[derive(Debug, Default, Clone, Copy)]
pub struct MacInterfaceTable;

/// Frees the list `getifaddrs` returned.
struct List(*mut libc::ifaddrs);

impl Drop for List {
    #[allow(
        unsafe_code,
        reason = "freeifaddrs of getifaddrs's own list (ADR 0009)"
    )]
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` is the non-null list `getifaddrs` returned; it is freed once, here.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            unsafe { libc::freeifaddrs(self.0) };
        }
    }
}

impl InterfaceTable for MacInterfaceTable {
    #[allow(
        unsafe_code,
        reason = "getifaddrs and reads through its list's pointers (ADR 0009)"
    )]
    fn entries(&self) -> Result<Vec<IfEntry>, IfError> {
        let mut head: *mut libc::ifaddrs = std::ptr::null_mut();
        // SAFETY: `head` is a valid out-pointer; on success the OS stores its list there.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let rc = unsafe { libc::getifaddrs(&raw mut head) };
        if rc != 0 {
            return Err(IfError::Os(
                std::io::Error::last_os_error().raw_os_error().unwrap_or(0),
            ));
        }
        let list = List(head);
        let mut out: Vec<IfEntry> = Vec::new();
        let mut cur = list.0;
        while !cur.is_null() {
            // SAFETY: `cur` is a non-null node of the list, alive until `list` drops.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            let node = unsafe { &*cur };
            cur = node.ifa_next;
            if node.ifa_name.is_null() {
                continue;
            }
            // SAFETY: a non-null `ifa_name` is a NUL-terminated string owned by the list.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            let name = unsafe { CStr::from_ptr(node.ifa_name) }
                .to_string_lossy()
                .into_owned();
            let at = if let Some(i) = out.iter().position(|e| e.name == name) {
                i
            } else {
                out.push(IfEntry {
                    name,
                    addrs: Vec::new(),
                    counters: None,
                });
                out.len() - 1
            };
            if node.ifa_addr.is_null() {
                continue;
            }
            // SAFETY: a non-null `ifa_addr` points to a `sockaddr` owned by the list.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            let family = i32::from(unsafe { (*node.ifa_addr).sa_family });
            match family {
                libc::AF_INET => {
                    // SAFETY: an `AF_INET` `sockaddr` is a `sockaddr_in`; `read_unaligned`
                    // copies it out of the list's buffer.
                    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
                    let sin = unsafe {
                        std::ptr::read_unaligned(node.ifa_addr.cast::<libc::sockaddr_in>())
                    };
                    let ip = Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr));
                    out[at].addrs.push(IpAddr::V4(ip));
                }
                libc::AF_INET6 => {
                    // SAFETY: an `AF_INET6` `sockaddr` is a `sockaddr_in6`; copied out unaligned.
                    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
                    let sin6 = unsafe {
                        std::ptr::read_unaligned(node.ifa_addr.cast::<libc::sockaddr_in6>())
                    };
                    out[at]
                        .addrs
                        .push(IpAddr::V6(Ipv6Addr::from(sin6.sin6_addr.s6_addr)));
                }
                libc::AF_LINK if !node.ifa_data.is_null() => {
                    let ptr = node.ifa_data.cast::<libc::if_data>();
                    // SAFETY: an `AF_LINK` entry's non-null `ifa_data` is its `struct if_data`;
                    // copied out unaligned.
                    // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
                    let data = unsafe { std::ptr::read_unaligned(ptr) };
                    out[at].counters = Some(RawCounters {
                        rx: data.ifi_ibytes,
                        tx: data.ifi_obytes,
                    });
                }
                _ => {}
            }
        }
        drop(list);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};

    use ocui_core::traffic::{InterfaceTable as _, find_sample};

    use super::MacInterfaceTable;

    /// T70: the real table lists the loopback with its address and counters; core's selection
    /// refuses it (not a `utun` name).
    #[test]
    fn real_table_lists_loopback() {
        let entries = MacInterfaceTable.entries().unwrap();
        let lo = entries.iter().find(|e| e.name == "lo0").unwrap();
        let localhost = IpAddr::V4(Ipv4Addr::LOCALHOST);
        assert!(lo.addrs.contains(&localhost), "{lo:?}");
        assert!(lo.counters.is_some(), "{lo:?}");
        assert_eq!(find_sample(&entries, localhost), None);
    }
}
