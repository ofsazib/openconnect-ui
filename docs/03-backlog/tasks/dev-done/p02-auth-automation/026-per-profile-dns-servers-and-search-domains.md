---
task: 026
title: [Desktop] Per-Profile DNS servers and search domains
type: Story
priority: P2
status: Merged to dev
epic: MFA, SSO, launch at login, Trusted networks, split tunnel
parent:
depends_on: [025]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §F13 (per-Profile DNS override), §Non-functional (Security); app.md _Privileged helper and IPC_
adr_refs: [0001]
fr_refs: [FR-NET-002]
security_sensitive: true # new validated inputs reaching the root-run wrapper
data_loss: false
estimate: 3
created: 2026-11-25
---

# 026 — [Desktop] Per-Profile DNS servers and search domains

## 1. Objective

Let a Profile replace the DNS servers and search domains the gateway pushes, applied only while
connected and restored on disconnect, through the app's own wrapper (025) so the Helper's
command set doesn't grow. This settles spec gap 10 for DNS.

## 2. Scope

- Profile gains `dns` (closed list): `mode = "server" | "custom"` (default `server`),
  `servers` (1–4 IP addresses, IPv4 or IPv6, used in `custom`), `search_domains` (0–8 domain
  names, used in `custom`; both lists refused non-empty in `server`). `profiles.toml` `schema_version` 4 with a v3 → v4 migration (`mode = "server"`).
- Rules: servers — a unicast IP, not loopback/unspecified/multicast/link-local, no duplicates;
  domains — LDH labels (letters, digits, `-`, not starting/ending with `-`), each label 1–63,
  total ≤ 253, lower-cased, no trailing dot, no duplicates, IDN stored as punycode.
- 025's wrapper: in `custom` mode reads `OCUI_DNS_<n>` and `OCUI_SEARCH_<n>`, re-validates with a
  strict pattern, and sets `INTERNAL_IP4_DNS` (every server, Profile order — vpnc-script's macOS branch reads only this one and takes IPv6 too), `INTERNAL_IP6_DNS` (the IPv6 servers), space-separated, and
  `CISCO_DEF_DOMAIN` before `exec`ing vpnc-script; `server` mode leaves openconnect's values
  untouched.
- Helper: `ProfileWire.dns` validated; the child env gains the `OCUI_DNS_*`/`OCUI_SEARCH_*`
  variables (no new command).
- Settings: a `DNS` section — `Use the server's DNS` / `Use these DNS servers` with a servers list
  and a `Search domains` list; inline validation.

## 3. Out of Scope

- Per-domain split DNS (`/etc/resolver` files) — Known limit 1.
- DNS-over-HTTPS/TLS; the kill switch (P3, the rest of gap 10).

## 4c. Technical Requirements — Desktop

- Design reference: 025's Routing section.
- Menus / windows: the DNS section in Settings.
- Platform code: none new in the Agent; the wrapper (025) applies the values; vpnc-script sets and
  restores DNS through `scutil` on macOS.
- Threads: unchanged.
- Stored data: `profiles.toml` v4 (`dns`). No secrets.
- Processes and IPC: `ProfileWire.dns`; child env additions only.
- OS states: disconnect / teardown / suspend (014) → vpnc-script's disconnect phase restores the
  previous DNS, as for server DNS.
- Accessibility: lists labelled; inline errors.

## 5. Functional Requirements

- FR-NET-002 — full: per-Profile DNS override (servers and search domains) while connected.

## 6. Acceptance Criteria

- v3 → v4 migration round-trips; each refused server or domain shape gives a field error;
  `custom` with no server is refused (FR-NET-002).
- The Helper refuses a `Connect` whose `dns` fails validation; the child env holds exactly `PATH`,
  025's `OCUI_*` routing variables and the DNS variables for that Profile (FR-NET-002).
- The wrapper, given valid DNS variables, passes exactly `INTERNAL_IP4_DNS`, `INTERNAL_IP6_DNS`
  and `CISCO_DEF_DOMAIN` to the fake vpnc-script; in `server` mode it passes openconnect's values
  unchanged; any value outside its pattern → non-zero exit, vpnc-script not run (FR-NET-002).
- No new Helper command exists for DNS (the command-set test is unchanged) (FR-NET-002).
- With a real gateway (QA / 016): `scutil --dns` shows the custom servers and search domains while
  connected, and the previous configuration after disconnect (FR-NET-002).

## 8. Edge Cases

- Only IPv6 servers on an IPv4-only tunnel → set but unreachable (the user's choice); documented
  in the Settings help text.
- 4 servers + 8 domains → fits the env limits easily.
- Known limits:
  1. No per-domain split DNS: all names resolve through the custom servers while connected.
  2. Correct restore on disconnect depends on vpnc-script's disconnect phase running; a SIGKILL'd
     openconnect (006 Known limit 2) can leave DNS changed until the next connect/disconnect.
  3. In a split tunnel a custom server outside the Tunnel's networks is queried outside the Tunnel
     (vpnc-script adds no host route for DNS servers); a 025 `extra` route covers it.
  4. vpnc-script's macOS branch gives `scutil` `d.add DomainName $CISCO_DEF_DOMAIN` unquoted, so
     with several search domains `DomainName` is what `scutil` makes of several words;
     `SearchDomains` gets them all (QA reads `scutil --dns`).
  5. On disconnect vpnc-script runs `networksetup -setdnsservers <active service> Empty`, as it
     already does for the gateway's DNS: a DNS server set by hand on that service is cleared.
  6. The server reserved list is closed: private, CGNAT, ULA and documentation addresses, NAT64
     `64:ff9b::/96` and the discard prefix `100::/64` are accepted (all outside `::/16`).
  7. `scutil` `ServerAddresses` and resolv.conf get IPv6 servers in the expanded text form (e.g.
     `2620:00fe:0000:0000:0000:0000:0000:00fe`); `scutil --dns` may show them compressed.

## 8b. Hostile shapes

- Guard: DNS values at the Agent, Helper and wrapper. Threat model: a Profile value becoming shell
  code in the root wrapper, or a hostile DNS setting. Refused, each a §13 test: `1.1.1.1; id`,
  `$(id)`, `8.8.8.8\n`, `127.0.0.1`, `0.0.0.0`, `224.0.0.1`, `fe80::1`, a 5th server, `-x.com`,
  `x..com`, `a.com.` (trailing dot refused), a 64-char label, a 254-char name, `exa mple.com`,
  `*.com`.

## 9. Dependencies

- 025 (wrapper, Profile schema v3; through it 020, 005, 006, 011).

## 9b. Interactions with merged work

- 025's wrapper gains the DNS block; its shell tests gain rows; its unknown-env rule still holds.
- 001/020/025's `profiles.toml`: v4 migration.
- 006's child-env test gains the DNS variables.
- Register gap 10: DNS needs no new Helper command (settled here); the kill switch part stays with
  P3.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.

## 11. QA Notes

- Profile with custom DNS 9.9.9.9 and search domain `corp.example`, connect → `scutil --dns`
  shows them; `ping host` resolves via `corp.example`; disconnect → original DNS back.

## 12. Story Points / Estimate

- 3

## 13. Testing Requirements

### Desktop

- [ ] Migration v3 → v4; each Guard shape refused at all three layers.
- [ ] Child env exact for each (routing, dns) combination.
- [ ] Wrapper shell tests: custom → exact DNS env to the fake vpnc-script; server → untouched;
      invalid → exit non-zero, fake not run.
- [ ] Command-set test unchanged (no DNS command).
- [ ] Core validation in `ocui-core`; Settings lists via the egui state model.

## 14. Spec Reference Summaries (Pre-fetched)

- §F13: per-Profile DNS override.
- vpnc-script: on macOS applies `INTERNAL_IP4_DNS` (IPv4 or IPv6 addresses) and `CISCO_DEF_DOMAIN` on connect and restores the previous DNS on disconnect (via `scutil`, resolv.conf and `networksetup`), both only when `INTERNAL_IP4_DNS` is non-empty; `INTERNAL_IP6_DNS` is read only by its BSD branch.
- Register gap 10: DNS override and kill switch need Helper changes; this task delivers DNS
  through 025's wrapper with no new command; the kill switch is P3.
