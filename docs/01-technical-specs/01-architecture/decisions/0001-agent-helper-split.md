# 1. Split the app into a user Agent and a root Helper

- Status: accepted
- Date: 2026-11-25

## Context

openconnect needs root for the tun device, routes and DNS, while the VPN password lives in the
user's login Keychain, which a root process can't read.

## Decision

Two binaries: the Agent (user, menu bar) reads the Keychain and owns the Reconnect policy; the
Helper (root LaunchDaemon) is the only process that runs openconnect and takes one validated
command at a time over a Unix socket. Secrets go Agent → socket → Helper → openconnect stdin.

## Consequences

- Install and update are more involved (`SMAppService`, signed bundle); dev builds use an
  admin-prompt installer.
- Every new capability that needs root widens the Helper's fixed command set and gets refusal tests.
- **Revisit trigger:** a Network Extension (Packet Tunnel) based design becomes viable for openconnect.
