---
task: 032
title: [Desktop] Kill switch that blocks traffic outside the Tunnel with pf
type: Story
priority: P3
status: In Progress
epic: Kill switch, import, signed and notarized releases
parent:
depends_on: [026]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §F16, §Non-functional (Security: fixed command set); app.md _Privileged helper and IPC_; ADR 0001
adr_refs: [0001]
fr_refs: [FR-NET-003]
security_sensitive: true # a root firewall guard; Helper command set widened; fail-closed network state
data_loss: false
estimate: 5
created: 2026-11-25
---

# 032 — [Desktop] Kill switch that blocks traffic outside the Tunnel with pf

## 1. Objective

When a Profile has the kill switch on, nothing leaves the Mac outside the Tunnel from the moment
the user connects until the user disconnects — including during drops and reconnects — using pf
rules the root Helper installs and removes. This settles the rest of spec gap 10.

## 2. Scope

- Profile gains `kill_switch` (bool, default false) and `allow_lan` (bool, default false):
  `profiles.toml` `schema_version` 5 with a v4 → v5 migration (both false).
- Rules (closed list), loaded into the anchor `com.apple/250.dev.ofsazib.openconnect-ui` (evaluated
  by macOS's default `pf.conf` without editing it) via `pfctl -a <anchor> -f -` (rules on stdin,
  no temp file), and pf enabled with a reference token (`pfctl -E`, released with `pfctl -X
<token>`):
  - pass on `lo0`; pass on `utun0`–`utun63`; pass out to each resolved gateway address on the
    Profile's port (TCP and UDP, for DTLS); pass DHCP (UDP 67/68); with `allow_lan`, pass out to and in from the local subnets of the active non-tunnel interfaces (and multicast 224.0.0.0/4, ff02::/16
    for discovery); block everything else out and in (IPv4 and IPv6) on non-tunnel interfaces.
- Helper: when `Connect`'s `ProfileWire.kill_switch` is true, before spawning openconnect:
  resolve the server host (`getaddrinfo`, before rules go up), build the rules, load them, write
  the state file, then connect. The rules stay through `Exited`, reconnects (010/014) and
  `Suspend`; they're removed on the user's `Disconnect` (the Agent sends it only for user
  actions) and on `KillSwitchOff {}`.
- New command `KillSwitchOff {}` (escape hatch): flush the anchor, release the token, delete the
  state file; reply `KillSwitchCleared`.
- State file `/Library/Application Support/dev.ofsazib.openconnect-ui/killswitch.toml`
  (root:wheel 0600): `active`, `profile_id`, gateway addresses, `allow_lan`, the pf token. On
  Helper start: state `active` → reload the rules (fail closed) and report `KillSwitchActive` in
  `Status`; no state → flush any leftover anchor.
- Agent: Settings (011) Profile toggles `Kill switch` and `Allow local network` (with a one-line
  explanation); menu: while active and idle, exited, suspended or disconnecting (no reconnect, sign-in or connecting row), status `Kill switch on — internet blocked`; whenever active and not connected, an item `Turn Off Kill Switch` (sends `KillSwitchOff` and cancels the Reconnect policy); when the Helper reports `Degraded` (the rules could not be restored), status `Kill switch not applied — traffic may leak` instead of the blocked line, with the same item; icon uses the error variant.
- `make helper-uninstall` (002) and `Remove Helper` (029) flush the anchor and delete the state file before unregistering (Remove Helper: when 029 merges; Known limit 10).

## 3. Out of Scope

- A global (non-per-Profile) kill switch; blocking specific apps; IPv6-only special cases beyond
  blocking.

## 4c. Technical Requirements — Desktop

- Design reference: 011's Settings toggles; 009's menu.
- Menus / windows: the two Profile toggles; the menu status and `Turn Off Kill Switch` item.
- Platform code: `pfctl` run by the Helper with a fixed argv (no shell), rules on stdin, built by a
  pure `ocui-core::killswitch` rule builder from typed addresses.
- Threads: rule load runs on the Helper's kill-switch worker thread before spawn (5 s per operation; the start task waits at most 12 s).
- Stored data: the root-owned state file (addresses and a token; no secrets).
- Processes and IPC: `ProfileWire.kill_switch`/`allow_lan`; `KillSwitchOff {}` command;
  `KillSwitchCleared` reply; `Status` gains `kill_switch: Active | Inactive | Degraded` (`Degraded`: the state file says active but restoring the rules failed; human decision on plan review R1, 2026-11-30).
- OS states: sleep (014 `Suspend`) → rules stay; wake → reconnect through the gateway pass rule;
  network change → the LAN subnets are recomputed and the rules reloaded (on `Kick`); Helper
  crash → rules stay (fail closed), restored on restart; reboot → the Helper restores them from the
  state file at start.
- Accessibility: toggles and the escape item labelled.

## 5. Functional Requirements

- FR-NET-003 — full: kill switch — pf rules block non-Tunnel traffic while "connected" is the
  desired state.

## 6. Acceptance Criteria

- The rule builder emits exactly the closed list in §2 for each (gateway addresses, `allow_lan`,
  local subnets) input (golden tests); no rule is built from untyped text (FR-NET-003).
- With the kill switch on, the Helper loads the rules and writes the state file **before**
  spawning openconnect; a load failure → `Connect` fails with `KillSwitchFailed`, nothing spawned
  (FR-NET-003).
- Rules stay through `Exited`, a reconnect and `Suspend`; they're removed on the user's
  `Disconnect` and on `KillSwitchOff` (state file deleted, token released) (FR-NET-003).
- A Helper restart with the state file present reloads the rules before serving any peer; without
  it, any leftover anchor is flushed (FR-NET-003).
- `KillSwitchOff` with extra fields → `Malformed`; before Hello → `OutOfOrder` (FR-NET-003).
- `pfctl` is run with a fixed argv; the rules go on stdin; nothing from the Profile reaches argv
  (FR-NET-003).
- With a real gateway (QA): while connected, `curl` to an outside IP over the physical interface
  fails and through the Tunnel works; kill openconnect → outside traffic stays blocked until
  reconnect; `Turn Off Kill Switch` restores normal traffic (FR-NET-003).
- Uninstall / Remove Helper leave no anchor rules and no state file (Remove Helper: when 029 merges; Known limit 10) (FR-NET-003).

## 8. Edge Cases

- Gateway hostname resolves to several addresses → all allowed; re-resolved on each user connect.
- The gateway's address changes while blocked (DNS change) → reconnect fails; the escape hatch is
  needed (Known limit 1).
- A captive portal (hotel Wi-Fi) can't load while blocked → the user turns the kill switch off.
- Another app also uses pf → our anchor is separate; the reference token keeps pf enabled only as
  long as someone holds it.
- Known limits:
  1. If the gateway's IP changes while the kill switch blocks DNS, reconnects fail until the user
     turns it off.
  2. Traffic before the user's first connect is not blocked (the switch covers "connected is
     desired" only).
  3. Captive portals need the kill switch turned off.

## 8b. Hostile shapes

- Guard 1, rule content. Threat model: a Profile value or gateway response injecting pf syntax
  (opening the firewall) into a root `pfctl`. Allow-list: rules built from typed `IpAddr`,
  `IpNet`, port `u16` and the fixed templates. Refused / neutralized, each a §13 test: a server
  host resolving to `0.0.0.0` or `::` (refused; also IPv4-mapped, broadcast and multicast addresses), a hostname with pf syntax (never reaches rules:
  only resolved addresses do), a LAN subnet of `0.0.0.0/0` from a misconfigured interface
  (refused: that subnet alone is skipped with a warning; IPv4 prefixes below /8 and IPv6 below /16 are refused too), 64+ gateway addresses (capped at 16).
- Guard 2, fail-closed state. Threat model: a crash or restart opening a leak, or a tampered state
  file. Refused: a state file that's a symlink, not root-owned, mode 0644, or has extra keys →
  treated as `active` with the safe rules (block all but loopback, DHCP and utun0–utun63) under a fresh pf token (the file's token is never released) and the file replaced by a safe record, until `KillSwitchOff`; a leftover anchor without a state file → flushed.
- Guard 3, `KillSwitchOff`. Only the allowed peer (and 030's signature in release builds); no
  fields.

## 9. Dependencies

- 026 (Profile schema v4; through it 025, 020, 006's command set, 011's Settings, 014's
  `Suspend`/`Kick`).

## 9b. Interactions with merged work

- 006's command set gains `KillSwitchOff`; `Status` gains `kill_switch`; refusal table rows.
- 010/014: reconnects and suspend run with the rules up; the gateway pass rule makes them work.
- 002/029 uninstall paths flush the anchor (their closed delete lists gain the state file).
- 001→026's `profiles.toml` chain: v5.
- Register gap 10: kill switch part settled here (new command `KillSwitchOff`, fail closed).

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- macOS's `/etc/pf.conf` includes `anchor "com.apple/*"`, so a sub-anchor there is evaluated
  without editing system files.

## 11. QA Notes

- Turn on the kill switch for a Profile, connect, run `curl -4 https://example.com` with the
  Tunnel up → works; `sudo pkill -9 openconnect` → curl fails until the reconnect; disconnect →
  everything works; reboot while connected-with-kill-switch → after login, traffic blocked until
  reconnect; `Turn Off Kill Switch` → normal.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] Golden tests of the rule builder for each input combination; each Guard 1 shape.
- [ ] Ordering: rules loaded and state written before spawn (fake `pfctl`, fake openconnect).
- [ ] Rules kept through `Exited`/reconnect/`Suspend`; removed on user Disconnect and
      `KillSwitchOff`.
- [ ] Helper restart with / without state file; each Guard 2 state-file shape → fail closed.
- [ ] `pfctl` argv fixed, rules on stdin (fake records them).
- [ ] Uninstall/Remove flush the anchor and delete the state file.
- [ ] Real pf behaviour: QA steps (root and a real gateway).

## 14. Spec Reference Summaries (Pre-fetched)

- §F16: kill switch — pf rules blocking non-Tunnel traffic while "connected" is desired.
- §Non-functional: the Helper accepts only its fixed command set; register gap 10: the kill switch
  needs new Helper commands (here: `KillSwitchOff`; the rules ride on `Connect`).
- ADR 0001: every new root capability widens the fixed command set and gets refusal tests.
