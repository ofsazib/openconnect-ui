# 9. `unsafe` also for the interface counters (`getifaddrs`)

- Status: accepted
- Date: 2026-11-30

## Context

The menu's traffic counter line (task 027, FR-STAT-001) needs the byte counters of the Tunnel's
`utun` interface. On macOS they come from `getifaddrs`: each `AF_LINK` entry's `ifa_data` is a
`struct if_data` with 32-bit `ifi_ibytes` / `ifi_obytes`; `nix::ifaddrs` (safe) drops `ifa_data`.

## Decision

`unsafe` is also allowed in `crates/agent/src/platform/ifstats.rs`, through `libc`: the
`getifaddrs` and `freeifaddrs` calls and the reads through the list's pointers (`ifa_name`,
`ifa_addr`, `ifa_data`), each one block with a `// SAFETY:` comment; the list is freed by a drop
guard. The counters are 32 bit, so the OS-neutral core adds deltas modulo 2³². Rejected:
`sysctl(NET_RT_IFLIST2)` (64-bit counters, but more `unsafe`: walking variable-length
`if_msghdr2` records) and a system-information crate (a dependency tree for one read).

## Consequences

- ADR 0006's and 0007's "`unsafe` is allowed in `platform/login_item.rs` and `platform/power.rs`
  only" now also names `platform/ifstats.rs`; their decisions are otherwise unchanged.
- More than 4 GiB in one direction between two readings (5 s) is undercounted (task 027 Known
  limit 5).
- **Revisit triggers:** a safe crate exposes `ifa_data` / 64-bit counters (drop the `unsafe`); QA
  sees counters wrap at real Tunnel speeds → move to `NET_RT_IFLIST2`.
