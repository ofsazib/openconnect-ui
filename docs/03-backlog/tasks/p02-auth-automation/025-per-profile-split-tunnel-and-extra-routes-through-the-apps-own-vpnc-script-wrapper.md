---
task: 025
title: [Desktop] Per-Profile split tunnel and extra routes through the app's own vpnc-script wrapper
type: Story
priority: P2
status: In Progress
epic: MFA, SSO, launch at login, Trusted networks, split tunnel
parent:
depends_on: [020]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §F13, §Non-functional (Security: Helper only validated Profile fields; pinned paths); tech §6; app.md _Privileged helper and IPC_
adr_refs: [0001]
fr_refs: [FR-NET-001]
security_sensitive: true # a root-run script and new validated inputs that reach it; argv closed list changed
data_loss: false
estimate: 5
created: 2026-11-25
---

# 025 — [Desktop] Per-Profile split tunnel and extra routes through the app's own vpnc-script wrapper

## 1. Objective

Let each Profile choose which traffic goes through the VPN — whatever the gateway pushes, or only
listed networks — and add extra networks, without ever running a user-chosen script as root.

## 2. Scope

- Profile (001) gains `routing` (closed list): `mode = "server" | "only"` (default `server`),
  `include` (CIDR list, used in `only` mode, 1–64 entries), `extra` (CIDR list, 0–64 entries,
  added in either mode). `profiles.toml` `schema_version` 3 with a v2 → v3 migration (every
  Profile gets `mode = "server"`, empty lists).
- CIDR rule: IPv4 or IPv6 network in canonical form (host bits zero), prefix /8–/32 (IPv4) or
  /16–/128 (IPv6); refused: `0.0.0.0/0`, `::/0`, loopback, link-local, multicast, unspecified,
  duplicates.
- A root-owned wrapper `packaging/vpnc-wrapper.sh` installed by `make helper-install` (005's
  script) to `/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui.vpnc-wrapper`
  (root:wheel 0755) and removed by uninstall; 005's `verify()` checks it like the binary.
  It reads only `OCUI_ROUTING_MODE`, `OCUI_INCLUDE_<n>`, `OCUI_EXTRA_<n>`, re-validates each
  value with a strict shell pattern (digits, `.`, `:`, hex, `/` only), sets
  `CISCO_SPLIT_INC`/`CISCO_SPLIT_INC_<n>_ADDR/MASK/MASKLEN` (and the IPv6 equivalents) for
  `only` mode, appends `extra` entries, then `exec`s the pinned vpnc-script with the same
  arguments. Anything unexpected → exit non-zero, connection fails closed.
- 005's argv closed list: `--script=` now always names the wrapper (the wrapper runs the pinned
  vpnc-script).
- Helper (006): `Connect`'s `ProfileWire` carries `routing`; validated through the same types;
  the Helper sets the `OCUI_*` variables in the child's environment (the only additions to its
  fixed `PATH`-only env).
- Settings (011): a `Routing` section — `Use the server's routes` / `Only these networks` (with a
  list editor) and `Also route these networks` (list editor); each entry validated inline.

## 3. Out of Scope

- DNS override (026). User-chosen scripts or `vpn-slice` (refused by design; Known limit 1).
- Excluding networks from the tunnel (`CISCO_SPLIT_EXC`) — later if needed.

## 4c. Technical Requirements — Desktop

- Design reference: 011's Settings sections.
- Menus / windows: the Routing section; list editors with Add/Remove and inline errors.
- Platform code: none new in the Agent; the wrapper is a POSIX shell script run by openconnect.
- Threads: unchanged.
- Stored data: `profiles.toml` v3 (`routing`). No secrets.
- Processes and IPC: `ProfileWire.routing` in `Connect`; child env gains `OCUI_*` variables only.
- OS states: unchanged; the vpnc-script restores routes on disconnect as before.
- Accessibility: list editors labelled; errors read with their field.

## 5. Functional Requirements

- FR-NET-001 — full, by design choice: per-Profile split tunnel and extra routes through the
  app's own root-owned wrapper around the pinned vpnc-script (instead of a user-chosen script such
  as `vpn-slice`).

## 6. Acceptance Criteria

- v2 → v3 migration round-trips; each refused CIDR shape gives a field error; `only` with an
  empty `include` is refused (FR-NET-001).
- The Helper refuses a `Connect` whose `routing` fails validation (`Malformed`, nothing spawned)
  (FR-NET-001).
- argv always has `--script=<wrapper path>`; no other script path can appear (exhaustive token
  test) (FR-NET-001).
- The child's env is exactly `PATH` plus the `OCUI_*` variables for that Profile (FR-NET-001).
- The wrapper, given valid variables, sets exactly the `CISCO_SPLIT_INC*` variables for the lists
  and `exec`s the pinned vpnc-script with its arguments (shell test with a fake vpnc-script that
  records its env and argv) (FR-NET-001).
- The wrapper exits non-zero without running vpnc-script on any value outside its pattern, an
  unknown `OCUI_ROUTING_MODE`, or more than 64 entries (FR-NET-001).
- `verify()` refuses a wrapper that is a symlink, not root-owned, or group/world-writable; install
  copies it 0755 root:wheel and uninstall removes it (FR-NET-001).
- With a real gateway (QA / 016): `only` mode routes only the listed networks through the utun
  interface; `extra` networks are added (FR-NET-001).

## 8. Edge Cases

- Overlapping CIDRs (10.0.0.0/8 and 10.1.0.0/16) → accepted (the routing table resolves them).
- IPv6 entries on a gateway without IPv6 → vpnc-script skips them.
- `server` mode with `extra` entries → server routes plus extras.
- Known limits:
  1. `vpn-slice` and other user scripts aren't supported: a user-chosen script would run as root.
  2. Excludes aren't supported yet.
  3. The wrapper depends on the vpnc-script's `CISCO_SPLIT_INC` variables (stable in Homebrew's
     vpnc-script).

## 8b. Hostile shapes

- Guard 1, CIDR validation (Agent, Helper and wrapper — three layers). Threat model: a Profile
  value reaching a root shell script as code, or routing all traffic in a way the user didn't
  mean. Refused, each a §13 test: `10.0.0.0/8; rm -rf /`, `$(id)`, `` `id` ``, `10.0.0.1/8` (host
  bits), `0.0.0.0/0`, `::/0`, `127.0.0.0/8`, `169.254.0.0/16`, `fe80::/10`, `224.0.0.0/4`, a
  newline inside, 65 entries, `10.0.0.0/33`, an IPv4-mapped IPv6 wildcard.
- Guard 2, the wrapper. Threat model: a swapped wrapper or vpnc-script run as root; env injection
  beyond the `OCUI_*` names. Refused: wrapper symlink / user-owned / 0775; an extra env variable
  (`OCUI_SCRIPT`, `PATH` override) — the wrapper ignores every name not in its list and uses an
  absolute path for vpnc-script.
- Guard 3, argv. `--script=` can only be the wrapper (by construction in the builder).

## 9. Dependencies

- 020 (Profile schema v2 and its migration chain; through it 005's install script and pinned
  paths, 006's `Connect`, 011's Settings).

## 9b. Interactions with merged work

- 001/020's `profiles.toml`: v3; their migration tests gain rows.
- 005's argv list and `verify()`: the wrapper replaces the vpnc-script in `--script=` and is
  verified the same way; 002/005's install/uninstall closed lists gain one path.
- 006's child env: `PATH` plus `OCUI_*` (its env test changes from "only PATH").
- 011's Settings gains the Routing section.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- Keep the wrapper POSIX `sh`, `set -eu`, no `eval`, absolute paths only.

## 11. QA Notes

- Profile with `Only these networks: 10.0.0.0/8`, connect → `netstat -rn` shows only 10/8 via
  utun; normal internet goes direct. Add an extra network → it appears too. Disconnect → routes
  removed.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] Migration v2 → v3; each Guard 1 shape refused in the Agent's type, the Helper's decode and
      the wrapper.
- [ ] argv exhaustive test: `--script=` is the wrapper path.
- [ ] Child env is exactly `PATH` + the `OCUI_*` set for each routing case.
- [ ] Wrapper shell tests: valid inputs → exact `CISCO_SPLIT_INC*` env passed to a fake
      vpnc-script; invalid → non-zero exit, fake never run; unknown env names ignored.
- [ ] `verify()` refuses each Guard 2 wrapper shape; install/uninstall handle the wrapper.
- [ ] Core CIDR rule tested in `ocui-core`; Settings list editor via the egui state model.

## 14. Spec Reference Summaries (Pre-fetched)

- §F13: split tunnel / custom routing — per-Profile vpnc-script path (e.g. `vpn-slice`) and extra
  routes; per-Profile DNS override (026). This task delivers the routing outcome with the app's
  own root-owned wrapper instead of a user-chosen script, which would run as root.
- §Non-functional: the Helper accepts only validated Profile fields; openconnect (and here its
  script) pinned and verified.
- vpnc-script: reads `CISCO_SPLIT_INC` (count) and `CISCO_SPLIT_INC_<n>_ADDR/MASK/MASKLEN` (and
  `CISCO_IPV6_SPLIT_INC_*`) to route only those networks through the tunnel.
