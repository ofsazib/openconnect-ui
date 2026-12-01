# 12. XPC Mach service replaces the Helper's Unix socket (`unsafe` for libxpc)

- Status: accepted
- Date: 2026-11-30

## Context

The Helper checked the peer's code signature once per Unix-socket connection, from the socket's
last user (`LOCAL_PEERTOKEN`). A socket cannot name the sender of a frame: a process that execs an
allowed binary after connecting, a forked holder writing with `sendfile`, or a holder reading with
`select`/`poll` passes the check (task 030 Known limit 10). Any nonce over the same socket is
readable by the same holders.

## Decision

Agent–Helper IPC moves to an XPC Mach service `<bundle id>.helper`, through the libxpc C API in one
`platform/xpc.rs` module per shipped binary (the only `unsafe` for it; the dev-only test probe in `ocui-test-support` has its own). Release builds set
`xpc_connection_set_peer_code_signing_requirement` (030's requirement) on every accepted
connection (a non-zero return cancels that connection); every message's audit token (`xpc_dictionary_get_audit_token` on the message, SPI; euid by `audit_token_to_euid`) is checked against the
allowed UID in all builds. Each message is a dictionary with one `data` field carrying the
unchanged `crates/core` frame. Rejected: `NSXPCConnection` through objc2 (a second message model,
Objective-C protocols from Rust); a MAC-and-encrypt channel over the socket (own crypto, key
distribution between root and the user); a nonce handshake only (closes exec-after-connect, not
the `sendfile` writer or the reading holder).

## Consequences

- Spec amendment A1; tasks 030.01 (transport; a team-id build binds no socket) and 030.02 (socket
  code removed). A dev build checks the UID only.
- **Revisit trigger:** Apple deprecates the libxpc peer-requirement API, or the minimum macOS
  drops below 12.
