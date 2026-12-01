# 8. Split tunnel through the app's own vpnc-wrapper, never a user-chosen script

- Status: accepted
- Date: 2026-11-27

## Context

The spec (§F13, FR-NET-001) asks for a per-Profile vpnc-script path (for example `vpn-slice`) and
extra routes. openconnect runs its `--script` as root, so any script a Profile could name would
run as root with the user's choice of code.

## Decision

`--script=` is always the root-owned `/Library/PrivilegedHelperTools/<bundle id>/openconnect/etc/vpnc-wrapper`
(`packaging/vpnc-wrapper.sh`, installed and checked against the copy's manifest, tasks 025, 031);
a Profile carries only validated routing (`server` / `only` mode, `include` and `extra` CIDR
lists), which the Helper passes as `OCUI_*` variables and the wrapper re-validates before it runs
the pinned vpnc-script. Rejected: a per-Profile script path and `vpn-slice`.

## Consequences

- Split tunnelling and extra routes work without root-run user code; excludes, per-host routing
  and `vpn-slice`'s other features are not available (task 025 Known limits 1 and 2).
- Task 026 delivers the per-Profile DNS override through the same wrapper (`OCUI_DNS_*` and
  `OCUI_SEARCH_*` variables, no new Helper command).
- **Revisit trigger:** users need a routing feature the wrapper's `CISCO_SPLIT_*` variables can't
  express; it goes into the wrapper as new validated variables, never as a user script path.
