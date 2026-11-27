# 026 — development plan

Task: [Desktop] Per-Profile DNS servers and search domains · branch
`task/026-per-profile-dns-servers-and-search-domains` · run: quick · security_sensitive · plan
review: yes.

## Decisions for plan review

The task doc leaves these open, or the code or the pinned vpnc-script forces a choice. _Built_ is
what the build does unless plan review rules otherwise. **D1 and D2 need a ruling**: both come from
reading Homebrew's vpnc-script (`/opt/homebrew/etc/vpnc/vpnc-script`, the file `make
helper-install` copies), and both make a task-doc sentence false.

| #   | Question | Built | Alternative | Where it bites | Tests |
| --- | -------- | ----- | ----------- | -------------- | ----- |
| D1  | **IPv6 servers (needs a ruling).** The pinned vpnc-script's macOS branch (`modify_resolvconf_generic`, lines 608–716) writes only `$INTERNAL_IP4_DNS` (resolv.conf `nameserver`, `scutil` `ServerAddresses`, `networksetup -setdnsservers`); `INTERNAL_IP6_DNS` is read only by the BSD `route nameserver` branch (line 945), not on macOS. | As the task doc says: IPv4 servers → `INTERNAL_IP4_DNS`, IPv6 servers → `INTERNAL_IP6_DNS`, both space-separated in Profile order. IPv6 servers are stored, sent and passed, but vpnc-script does not apply them on macOS: Known limit 3, the Settings help text says so, and §8's IPv6 edge case is rewritten (Doc fixes). | (b) `custom` needs at least one IPv4 server (`dns.servers` / new text "Add at least one IPv4 server"); IPv6 still only carried. (c) The wrapper also appends the IPv6 servers to `INTERNAL_IP4_DNS` (scutil, resolv.conf and networksetup accept IPv6), so they apply; departs from §2's "sets `INTERNAL_IP4_DNS` / `INTERNAL_IP6_DNS`" mapping. | wrapper, Settings help text, task doc §8 | T19, T27 |
| D2  | **DNS is applied only when `INTERNAL_IP4_DNS` is non-empty (needs a ruling).** vpnc-script runs `$MODIFYRESOLVCONF` at connect and `$RESTORERESOLVCONF` at disconnect only `if [ -n "$INTERNAL_IP4_DNS" ]` (lines 1061, 1126). | `custom` with only IPv6 servers → `INTERNAL_IP4_DNS` unset (the gateway's IPv4 servers are dropped too, as "replace" asks), so vpnc-script changes no DNS at all: the Mac keeps its own DNS while connected, and search domains are not applied either. Known limit 4; follows from D1 (b) would remove it. | Keep the gateway's `INTERNAL_IP4_DNS` when the Profile has no IPv4 server | wrapper | T19 |
| D3  | `profiles.toml` shape of `dns` | A `dns` sub-table per Profile (`[profile.dns]` or inline), closed keys `mode` (string), `servers`, `search_domains` (arrays of strings). In v4 each of the four is optional: absent `dns` / `mode` = `server`, absent list = empty. The encoder always writes all three keys. Mirrors 025's D1. | Flat `dns_mode`, `dns_servers`, `dns_search_domains` | codec | T7, T8 |
| D4  | Lists while `mode = "server"` | Both `servers` and `search_domains` refused when non-empty in the file and on the wire (`dns.servers` / `dns.search_domains`, `NotSupported`): `server` mode leaves openconnect's values untouched, so a stored list would be dead data. Settings keeps the typed rows while the window is open and hides both lists in `server` mode; a Save in `server` mode writes both lists empty and skips their checks (as 025's Plan fix F3). | Allow `search_domains` with server DNS (custom domains on top of the gateway's servers) — not in §2 | core `Dns`, Settings `validate` | T5, T25 |
| D5  | Server address rule ("a unicast IP, not loopback/unspecified/multicast/link-local") | `DnsServer::parse`: empty → `Empty`; > 45 bytes (the longest text std's `Ipv6Addr` parses, `ffff:ffff:ffff:ffff:ffff:ffff:255.255.255.255`) → `TooLong`; contains `:` → `Ipv6Addr::from_str`, else `Ipv4Addr::from_str`; a parse failure → `BadFormat` (the default branch: whatever std doesn't parse, including zone ids, brackets, prefixes, newlines, fullwidth digits); in the closed reserved list → `Reserved`. Reserved list: IPv4 `0.0.0.0/8`, `127.0.0.0/8`, `169.254.0.0/16`, `224.0.0.0/4`, `240.0.0.0/4` (reserved and the `255.255.255.255` broadcast: not unicast); IPv6 the three of 025's `RESERVED_V6`: `::/16` (unspecified, loopback, IPv4-mapped, IPv4-compatible), `fe80::/10`, `ff00::/8`. | 025's IPv4 list only (would accept `255.255.255.255`) | `profile/dns.rs`, wrapper | T1, T2, T21 |
| D6  | Server text form | Normalised, not refused: the stored and wired text is std's `Display` of the parsed address (IPv4 dotted decimal — std already refuses leading zeros; IPv6 RFC 5952 lowercase compressed), so `2001:DB8:0:0::1` is stored `2001:db8::1`. Differs from 025's `Cidr` (`NotCanonical`) because §2 asks domains to be normalised (lower-cased, punycode), and one rule for the whole DNS section reads better. | `NotCanonical` like 025 | `DnsServer` | T1 |
| D7  | Domain rule ("LDH … lower-cased … IDN stored as punycode") | `SearchDomain::parse`, the one constructor (Settings, file and wire alike, as 001's `ServerUrl` host): empty → `Empty`; > 1024 bytes raw → `TooLong`; a control char → `ControlChar`; whitespace → `Whitespace`; `idna::domain_to_ascii_cow(.., AsciiDenyList::STD3)` (UTS 46: lower-cases, maps, converts IDN labels to punycode; `DnsLength::Ignore`, `Hyphens::Allow` in idna 1.1) error → `BadFormat`; result > 253 bytes → `TooLong`; split on `.`: an empty label (`x..com`, `.x`, trailing dot `a.com.`) → `BadFormat`; a label > 63 bytes → `TooLong`; a label starting or ending with `-` → `BadFormat`; a byte outside `a-z 0-9 -` → `BadFormat` (default branch); a last label of digits only (`8.8.8.8`, `127.0.0.1`) → `BadFormat`. Stored text = the converted form. Single-label names (`corp`) pass. | Refuse uppercase / non-ASCII in the file and on the wire (`NotCanonical`) and convert only in Settings | `profile/dns.rs`, wrapper | T3, T4 |
| D8  | Duplicates | Refused within each list, compared after D6 / D7 normalisation (`2001:db8::1` = `2001:DB8::1`, `corp.example` = `CORP.example`), reported on the later entry as `Duplicate`. | — | `Dns::check`, Settings, wrapper | T5, T21, T25 |
| D9  | `custom` with no search domain | `CISCO_DEF_DOMAIN` is unset ("replace": the gateway's default domain is dropped). | Keep the gateway's domain | wrapper | T19 |
| D10 | Env names and value format | `OCUI_DNS_MODE` (`server` / `custom`, always set); `custom` only: `OCUI_DNS_<i>` (i 0–3) per server, value IPv4 canonical text, IPv6 fully expanded (8 groups of 4 lowercase hex digits, 025's D6 format without the prefix) so the wrapper re-validates by fixed globs; `OCUI_SEARCH_<i>` (i 0–7) per domain, value the stored ASCII text. Built by `DnsEnv::of(&Dns)` (only constructor); `ProfileEnv::of(&ProfileFields)` = `RoutingEnv` pairs then `DnsEnv` pairs, the one value `apply_tunnel_env` and `spawn` take. | Separate `spawn` parameters for routing and DNS | `openconnect/dns_env.rs`, `openconnect/profile_env.rs`, Helper `process` | T14, T15 |
| D11 | Wrapper reading and refusal | Same mechanics as 025's D9 / D18 (`present` / `value` helpers, `exit 3`, one stderr line naming the variable). `OCUI_DNS_MODE` absent, empty or not exactly `server` / `custom` → refuse `OCUI_DNS_MODE`. Indices `OCUI_DNS_0..4`, `OCUI_SEARCH_0..8`: index 4 / 8 present → refuse (over the cap); a gap or a present empty value → refuse. `custom` with no `OCUI_DNS_0` → refuse `OCUI_DNS_0`; `server` with any `OCUI_DNS_<i>` → refuse it, with any `OCUI_SEARCH_<i>` → refuse it. The DNS block reads and checks after the routing block and before the first `export`; every name it reads is unset before `exec`. | — | wrapper | T21, T22 |
| D12 | What the wrapper changes | `custom`: `INTERNAL_IP4_DNS` = the IPv4 servers joined by one space, or unset when there is none; `INTERNAL_IP6_DNS` likewise with the IPv6 servers (expanded form); `CISCO_DEF_DOMAIN` = the domains joined by one space, or unset (D9). `server`: none of the three is touched. `CISCO_SPLIT_DNS` is never touched (the macOS branch doesn't read it). Runs the same for every `reason` (pre-init, connect, disconnect, reconnect, attempt-reconnect), so the disconnect phase restores from the same values connect applied. | — | wrapper | T19, T20 |
| D13 | Field and reason names | `Field::{Dns, DnsMode, DnsServers, DnsSearchDomains}`: `key()` `dns`, `mode`, `servers`, `search_domains`; `Display` `dns`, `dns.mode`, `dns.servers`, `dns.search_domains`. No new `Reason`: `Empty`, `TooLong`, `ControlChar`, `Whitespace`, `BadFormat`, `Reserved`, `Duplicate`, `TooMany`, `NotInList`, `NotSupported` (docs of `Reserved`, `Duplicate`, `TooMany`, `NotSupported` widened). | New reasons `TrailingDot`, `LabelTooLong` | `profile/field.rs` | T12 |
| D14 | `MAX_FILE_BYTES` with DNS | **Raised from 1 MiB to 2 MiB (2 097 152).** 025's T9 file (100 largest Profiles) was 1 004 100 bytes; full DNS adds about 2 300 bytes per Profile (4 × 39-char servers, 8 × 253-char domains, keys) ≈ 230 000 → ≈ 1 234 000 > 1 048 576, so a store at the caps would save a file it then refuses to load (read-only). T9 asserts the new total is under the new cap and over the old one. | Lower the DNS caps, or check the encoded size in `ProfileStore` before writing | `profile/mod.rs`, `LoadError::TooLarge` | T9, T10 |
| D15 | IPC protocol version | Stays `2` (as 025's D11): Agent and Helper ship together; `dns` is a required key, so an older Agent's `Connect` gets `Malformed`. | Bump to 3 | `ipc` | T13 |
| D16 | Settings layout | A `DNS` section under Routing: radio group `DNS: Use the server's DNS` / `DNS: Use these DNS servers`; in `custom` only, the `DNS servers` list (rows `DNS servers, server <n>`, `Remove server <n> from DNS servers`, `Add server` labelled `Add server to DNS servers`, off at 4 rows) and the `Search domains` list (rows `Search domains, domain <n>`, `Remove domain <n> from Search domains`, `Add domain` labelled `Add domain to Search domains`, off at 8), then the help text `DNS_HELP`. Messages `SetDnsMode(DnsMode)`, `AddDnsEntry(DnsList)`, `RemoveDnsEntry(DnsList, usize)` (`DnsList::{Servers, SearchDomains}`), filtered like 025's routing messages. Validation runs at Save, like Routing. | Reuse `AddNetwork(RouteList)` with two new `RouteList` kinds | Settings model + view | T24–T27 |
| D17 | ADR | None new: ADR 0008 already decides the wrapper; a Consequences bullet records that DNS rides on it (Doc fixes). | ADR 0009 | docs | N/A |

`DNS_HELP` (Built for D1 / D2): "These servers answer every name while connected. vpnc-script on
macOS applies IPv4 servers only: with only IPv6 servers the Mac keeps its own DNS. In a split
tunnel, a server outside the Tunnel's networks is reached outside the Tunnel unless a route
covers it."

## Architecture & Design

### Core (OS-neutral, `ocui-core`)

- `profile/dns.rs` (new):
  - `DnsServer` — private `IpAddr`; only constructor `DnsServer::parse(&str) -> Result<DnsServer,
    Reason>` (D5); `Display` std's; `env_value()` (D10); `is_v6()`; `Debug` `DnsServer(v4|v6)`.
    `MAX_SERVER_BYTES = 45`, `RESERVED_SERVERS: [&str; 8]` (the D5 list, as text for the docs and
    the Settings test), checked through 025's `overlaps` helper made `pub(super)` in `routing.rs`
    with the host prefix (/32, /128).
  - `SearchDomain` — private `String`; only constructor `SearchDomain::parse(&str)` (D7);
    `as_str()`; `Debug` `SearchDomain(<redacted>)`. `MAX_DOMAIN_BYTES = 253`,
    `MAX_LABEL_BYTES = 63`, `MAX_DOMAIN_INPUT_BYTES = 1024`.
  - `DnsMode` — `Server` (default) | `Custom`; `ALL`, `as_str`, `TryFrom<&str>` (exact `server` /
    `custom`, else `dns.mode` / `NotInList`).
  - `DnsInput { mode: Option<String>, servers: Vec<String>, search_domains: Vec<String> }` (raw;
    `Default` = server, empty); `Debug` prints the mode and two counts.
  - `DnsError { error: FieldError, index: Option<usize> }`.
  - `Dns` — private `mode`, `servers: Vec<DnsServer>`, `search_domains: Vec<SearchDomain>`;
    `Dns::check(&DnsInput) -> Result<Dns, DnsError>`, order: mode; `servers` count > 4 →
    (`DnsServers`, `TooMany`) before any entry; each server parse, then duplicate against earlier
    servers; `search_domains` count > 8 → `TooMany`; each domain, then duplicate; then the mode
    rules: `custom` + no server → (`DnsServers`, `Empty`); `server` + a server → (`DnsServers`,
    `NotSupported`); `server` + a domain → (`DnsSearchDomains`, `NotSupported`). `Dns::parse`
    drops the index. Getters `mode()`, `servers()`, `search_domains()`, `to_input()`. `Debug` =
    mode and counts. `MAX_DNS_SERVERS = 4`, `MAX_SEARCH_DOMAINS = 8`.
- `profile/model.rs`: `ProfileInput.dns: DnsInput`; `ProfileFields.dns: Dns` (parsed last, after
  `routing`); `dns()` getter; `to_input()` writes it back; the `ProfileInput` `Debug` prints
  `dns` through `DnsInput`'s `Debug`.
- `profile/field.rs`: D13.
- `profile/codec.rs`: `SCHEMA_VERSION = 4`; `PROFILE_KEYS` (v4, 11 = v3 + `dns`),
  `PROFILE_KEYS_V3` (10, today's list), `PROFILE_KEYS_V2`, `PROFILE_KEYS_V1`; `DNS_KEYS` (3);
  `migrate`: 4 / 3 / 2 / 1 arms, every other version refused. `decode_profile`: `dns` must be a
  table (`WrongType{Dns}` else), keys from `DNS_KEYS` (`UnknownKey` else), `mode` a string,
  `servers` / `search_domains` arrays of strings (`WrongType` at the item's line else).
  `RouteLines` becomes `EntryLines` (the line of each entry of `routing.include`, `routing.extra`,
  `dns.servers`, `dns.search_domains`); an `Invalid` for a DNS field carries the refused entry's
  line through `Dns::check`'s index (else the key's line, else the `dns` table's). `encode`:
  `Record.dns: DnsRecord { mode, servers, search_domains }`, after `routing`.
- `profile/mod.rs`: `MAX_FILE_BYTES = 2_097_152` (D14); re-exports.
- `ipc/wire.rs`: `RawProfileWire.dns: RawDns { mode: String, servers: Vec<String>,
  search_domains: Vec<String> }`, required, `deny_unknown_fields`; decoded through
  `ProfileFields::parse` (so through `Dns::parse`); a refusal → `InvalidProfile` → `Malformed`.
- `openconnect/dns_env.rs` (new): `DnsEnv` — private `Vec<(String, String)>`; only constructor
  `DnsEnv::of(&Dns)`: `("OCUI_DNS_MODE", "server"|"custom")`, then `OCUI_DNS_<i>` per server
  (`env_value()`), then `OCUI_SEARCH_<i>` per domain; names from three fixed constants and an
  index below the cap (`take(MAX_…)`); `iter()`.
- `openconnect/profile_env.rs` (new): `ProfileEnv` — private `Vec<(String, String)>`; only
  constructor `ProfileEnv::of(&ProfileFields)` = `RoutingEnv::of(f.routing())` pairs then
  `DnsEnv::of(f.dns())` pairs; `iter()`.
- `openconnect/args.rs`: unchanged code (no DNS token; G4); its module doc names DNS too.
- `settings_model`: `Fields` gains `dns_mode: DnsMode`, `dns_servers: Vec<String>`,
  `search_domains: Vec<String>`; `FormEdit` gains `dns_mode`, `dns_servers`, `search_domains`
  (`Vec<Text<'a>>`, editable under the same `fields` flag); `SettingsMsg::{SetDnsMode,
  AddDnsEntry, RemoveDnsEntry}` in the four filter tables beside `SetRoutingMode`; `on_dns`
  (like `on_routing`): `SetDnsMode` while fields are enabled, `AddDnsEntry` while
  `add_dns_enabled(list)` (fields enabled, `custom`, rows below the cap), `RemoveDnsEntry` of an
  existing row while fields are enabled (clears the inline errors); `FormField::{DnsServerList,
  SearchDomainList, DnsServer(usize), SearchDomain(usize)}`; `FormField::of`: `DnsServers` →
  `DnsServerList`, `DnsSearchDomains` → `SearchDomainList`, `Dns` / `DnsMode` → `None`;
  `validate_dns` (D4, D8) after `validate_routing`; `SettingsView` gains `dns_mode`,
  `add_dns_server`, `add_search_domain`. `text.rs`: `field_text` rows below; `DNS_HELP`.
  - `field_text` additions: `Empty` + `DnsServerList` → "Add at least one DNS server";
    `TooMany` → "At most 4 DNS servers" (`DnsServerList`), "At most 8 search domains"
    (`SearchDomainList`), "At most 64 networks" (else); `Duplicate` → "Already in the list"
    (`DnsServer`, `SearchDomain`), "Already in a route list" (else); `Reserved` + `DnsServer` →
    "Not a unicast address (loopback, link-local, multicast, reserved or unspecified)";
    `BadFormat` + `DnsServer` → "Not an IP address (e.g. 9.9.9.9)", + `SearchDomain` → "Not a
    domain name (e.g. corp.example, no trailing dot)"; `TooLong` + `SearchDomain` → "Labels at
    most 63 characters, the name at most 253"; `NotSupported` + `DnsServerList` /
    `SearchDomainList` → "Only used with \"Use these DNS servers\"".

### Helper (`crates/helper`)

- `platform/process.rs`: `apply_tunnel_env(cmd, &ProfileEnv)`; `spawn(verified, argv, env:
  &ProfileEnv, mode)`.
- `tunnel/start.rs`, `tunnel/probe.rs`: `ProfileEnv::of(profile.fields())` (025's D10: the probe
  uses the same builder).

### Wrapper (`packaging/vpnc-wrapper.sh`)

After the routing reads and checks, before the first `export`: read `OCUI_DNS_MODE` (D11);
`read_dns` (`OCUI_DNS_0..4`, each checked by `check_server`: no `:` → `check_net "$v/32"` and
first octet < 240; `:` → `check_net "$v/128"`; duplicates by string against earlier servers —
both forms are fixed, so equal addresses have equal text); `read_search` (`OCUI_SEARCH_0..8`,
`check_domain`: `case` refuses empty, any byte outside `a-z0-9.-`, a leading or trailing `.`,
`..`, a label starting or ending with `-` (`-*`, `*-`, `*.-*`, `*-.*`); length ≤ 253 by `${#v}`
(ASCII-only by then); split on `.` with `IFS=.` under `set -f`: each label ≤ 63; last label not
all digits; duplicates by string); the mode rules (D11); then after the routing exports, D12;
`unset` every DNS name read; `exec`. Header comment rewritten to the new closed lists.

### Agent (`crates/agent`)

- `ui/settings_view.rs`: `dns_section` after `routing_section` (D16); module docs.
- `runtime/*`: unchanged code; `ProfileWire::new(profile)` carries `dns`.

### Threads

Unchanged: core is pure; the Settings model runs on the main thread; the Helper builds the env on
its Tunnel task before `spawn`; the wrapper runs in openconnect's child.

### IPC

`Connect` and `ProbeFingerprint`: `profile.dns = {"mode": "server"|"custom", "servers": [..],
"search_domains": [..]}`, all three keys required, no other key. No new command; `KNOWN_REQUESTS`
unchanged.

## Guards

| guard | mechanism | invariant | threat line | allow-list (closed) | default branch / unknown-construct test |
| ----- | --------- | --------- | ----------- | ------------------- | --------------------------------------- |
| G1a DNS values, Agent and Helper types | by construction: `DnsServer`, `SearchDomain`, `Dns` have private fields and one constructor each; `ProfileFields` (Settings, file) and `ProfileWire` (Helper decode) reach them only through `Dns::parse`; servers read std's parsed address, domains idna's output then a byte allow-list | every stored or wired server is a std-parsed IP outside the D5 list, ≤ 4, no repeat; every domain is 1–253 bytes of `a-z 0-9 - .` in 1–63-byte LDH labels, last label not all digits, ≤ 8, no repeat | protects against a Profile value reaching the root wrapper as code and against loopback / multicast / unspecified servers; not against a user listing a server they didn't mean (their choice) | D5 / D7 pass lists | server: std parse failure → `BadFormat` (the `Err` arm of `DnsServer::parse`); domain: the byte check `_ => BadFormat`; T2 / T4 rows with constructs defined in the test (`９.9.9.9`, `9.9.9.9%lo0`, `0x09.9.9.9`, `corp.exam ple`, `cörp.ex_ample`, `a.b.c.1`) |
| G1b DNS values, wrapper | `case` globs over a closed character set, then arithmetic (025's `check_net`) or label lengths | every `OCUI_DNS_<i>` is a D10-shaped address outside the D5 list; every `OCUI_SEARCH_<i>` passes the D7 byte, label and length rules; no repeat | protects the root vpnc-script against a value from a bypassed Helper; not against a swapped wrapper (025's G2a) | IPv4 `d.d.d.d` (no leading zero, ≤ 255, first octet 1–223 outside 127 and 169.254); IPv6 8 × `[0-9a-f]{4}` outside `0000:`, `fe80::/10`, `ff00::/8`; domains as D7 | every `case` ends in `*) refuse` / `return 1`; T21 rows include shapes no rule names (`9.9.9.9,1`, `٩.9.9.9`, `corp.example/`) |
| G2 wrapper env | the wrapper reads exactly `OCUI_DNS_MODE`, `OCUI_DNS_0..4`, `OCUI_SEARCH_0..8` (plus 025's names); in `custom` it changes exactly `INTERNAL_IP4_DNS`, `INTERNAL_IP6_DNS`, `CISCO_DEF_DOMAIN` | no other variable changes what vpnc-script sees; `server` mode changes no DNS variable | protects against `OCUI_DNS_FOO`, `OCUI_SEARCH_X`, `OCUI_DNS_99` changing anything; not against openconnect's own variables | the listed names | unknown names unread and passed through (T22: the fake sees them unchanged and the DNS variables as set) |
| G3 child env | by construction: `apply_tunnel_env(cmd, &ProfileEnv)` clears the env; `ProfileEnv` only from `&ProfileFields` | openconnect's env is exactly `PATH`, `STDBUF1`, `LC_ALL`, 025's `OCUI_*` routing names and `OCUI_DNS_MODE` plus the Profile's `OCUI_DNS_<i>` / `OCUI_SEARCH_<i>` | protects against the Helper's own env or a wire value adding names; not against openconnect adding its own | those names | `env_clear` first; T15 sets `OCUI_DNS_0`, `OCUI_SEARCH_9`, `INTERNAL_IP4_DNS`, `LANG` on the command before `apply_tunnel_env` → absent |
| G4 argv | by construction: `args::build` never reads `dns()` | no DNS value reaches argv | protects against a DNS value becoming an openconnect flag; not against a changed binary | 025's token list | T32: argv equal for Profiles that differ only in `dns`, for every `AuthInput` |

## Test Table

All `planned`. "Both shells" = 025's T26 (`/bin/sh -c <path>` and `/bin/dash <path>`).

| source | test | red → green assertion | status |
| ------ | ---- | --------------------- | ------ |
| §13 core validation, AC1, §8b G1a servers, D5, D6 boundaries | T1 `profile::dns::tests::servers_accepted` (table) | `parse(x).to_string() == stored` for `9.9.9.9`, `1.0.0.0`, `126.255.255.255`, `128.0.0.0`, `169.253.255.255`, `169.255.0.0`, `223.255.255.255`, `1::1`, `fe7f::1`, `fec0::1`, `2001:DB8:0:0::1` → `2001:db8::1`, `2620:fe::fe`; `env_value` `9.9.9.9` / `2620:00fe:0000:0000:0000:0000:0000:00fe` | planned |
| §8b servers, AC1 field errors, G1a default branch | T2 `profile::dns::tests::refused_server_shapes` (table, reason per row) | `Empty` ``; `TooLong` 46 bytes; `BadFormat` `1.1.1.1; id`, `$(id)`, `` `id` ``, `8.8.8.8\n`, `9.9.9.9/32`, `09.9.9.9`, `[2001:db8::1]`, `fe80::1%en0`, `９.9.9.9`, `0x09.9.9.9`, `9.9.9`, `corp.example`; `Reserved` `127.0.0.1`, `0.0.0.0`, `0.255.255.255`, `224.0.0.1`, `239.255.255.255`, `240.0.0.0`, `255.255.255.255`, `169.254.0.1`, `::`, `::1`, `::ffff:9.9.9.9`, `0:1::1`, `fe80::1`, `febf::1`, `ff00::1`, `ff02::1` | planned |
| §13, §8b domains, D7 | T3 `profile::dns::tests::domains_accepted` | stored text: `corp.example`, `Corp.EXAMPLE` → `corp.example`, `bücher.example` → `xn--bcher-kva.example`, `xn--bcher-kva.example` → itself, `a．com` (fullwidth dot) → `a.com`, `corp`, `a-b.c`, `x1.y2`, a 63-byte label, a 253-byte name | planned |
| §8b domains, AC1 field errors, G1a default branch | T4 `profile::dns::tests::refused_domain_shapes` (table, reason per row) | `Empty` ``; `Whitespace` `exa mple.com`, `corp.example ` ; `ControlChar` `corp.example\n`, `a\u{0}b`; `BadFormat` `-x.com`, `x-.com`, `x..com`, `.x.com`, `a.com.`, `*.com`, `a_b.com`, `$(id)`, `1.1.1.1; id`, `8.8.8.8`, `127.0.0.1`, `0.0.0.0`, `224.0.0.1`, `fe80::1`, `corp.example/`, `cörp.ex_ample`, `a.b.c.1`; `TooLong` a 64-byte label, a 254-byte name, 1025 bytes raw | planned |
| AC1 refusals, D4, D8, §8 4 + 8 | T5 `profile::dns::tests::dns_check_rules` | mode `server` / `custom` / absent ok, `Custom`, ``, `manual` → (`DnsMode`, `NotInList`); 4 servers ok, 5 (5th invalid) → (`DnsServers`, `TooMany`, no index); 8 domains ok, 9 → `TooMany`; `2001:db8::1` + `2001:DB8::1` → (`DnsServers`, `Duplicate`, index 1); `corp.example` + `CORP.example` → (`DnsSearchDomains`, `Duplicate`, 1); `custom` + none → (`DnsServers`, `Empty`); `server` + a server → (`DnsServers`, `NotSupported`); `server` + a domain → (`DnsSearchDomains`, `NotSupported`); `custom` + 0 domains ok; `Dns::default()` = server, empty; `to_input` reparses to itself | planned |
| no personal data in logs | T6 `profile::dns::tests::debug_holds_no_value` | `{:?}` of `DnsServer`, `SearchDomain`, `Dns`, `DnsInput`, `ProfileFields`, `ProfileInput` with `9.9.9.9` / `corp.example` holds neither | planned |
| codec key rules, D3 | T7 `codec_tests::v4_dns_key_rules`, `codec_tests::saved_file_holds_only_profile_keys` (dns keys `["mode", "search_domains", "servers"]`) | sub-table and inline table read; each key optional; unknown key in `dns` → `UnknownKey` with its line; `dns = "x"`, `mode = 1`, `servers = "x"`, `servers = [1]` → `WrongType` at the value's / item's line; a refused entry → `Invalid` at the entry's own line; `dns_errors_hold_no_value` (no `9.9.9.9`, `corp` in any `LoadError` text) | planned |
| AC1 v3 → v4 migration, §13, §9b | T8 `codec_tests::v3_loads_with_server_dns_and_encodes_v4`, `v2_…`/`v1_…` renamed `…_encodes_v4`, `schema_version_other_than_1_to_4_is_refused`, `tests/profile_store.rs::v3_file_is_saved_back_as_v4` | v3 file → every Profile `dns()` = default, no write on load; next save starts `schema_version = 4\n` and holds `[profile.dns]\nmode = "server"\nservers = []\nsearch_domains = []\n`; a v3 file with a `dns` key → `UnknownKey { key: "dns" }`, read-only, file unchanged; versions 0, 5, `i64::MAX` refused; a DNS change survives save + reload | planned |
| D14 file cap, proptest | T9 `codec_tests::largest_allowed_list_fits_in_the_cap` (extended: 4 `2fff:…` servers, 8 distinct 253-byte domains), `encode_decode_round_trip` (`arb_dns` strategy) | encoded length > 1 048 576 and < `MAX_FILE_BYTES`; `decode(encode(ps)) == ps`; proptest round trip | planned |
| D14 boundary | T10 `codec_tests::file_size_cap_is_checked_before_parsing`, `tests/profile_store.rs::oversize_file_is_refused_before_parse` (constants instead of literals) | exactly `MAX_FILE_BYTES` parses; `+1` → `TooLarge`; message "larger than 2 MiB" | planned |
| AC1 store round trip | T11 `tests/profile_store.rs::dns_change_survives_save_and_reload` | `custom` 9.9.9.9 + `corp.example` saved, reopened, equal | planned |
| D13 | T12 `profile::field` rows in `dns::tests::field_names` + `settings_model` `FormField::of` row | key / Display of the four new fields; `FormField::of` mapping | planned |
| AC2 wire, §8b G1a at the Helper decode, D15 | T13 `ipc::message::tests::dns_shapes_on_the_wire` (`refused_dns_shapes()`), `connect_refused_shapes` (+ `dns` missing) | valid `custom` round trips (`back["profile"]["dns"] == good`); each refused shape → `Malformed`: `dns` missing, `null`, a list, extra key `script`, `mode` `Custom`, `servers` a string, 5 servers, every §8b server shape in `servers`, every §8b domain shape in `search_domains`, `custom` with none, `server` with a server, `server` with a domain; same for `ProbeFingerprint` | planned |
| AC2 env closed list (core), §8 4 + 8 | T14 `openconnect::dns_env::tests::env_closed_list`, `openconnect::profile_env::tests::routing_then_dns` | `server` → `[OCUI_DNS_MODE=server]`; `custom` `9.9.9.9` → mode + `OCUI_DNS_0=9.9.9.9`; `custom` v4 + v6 + 2 domains → expanded v6, `OCUI_SEARCH_0..1`; 4 + 8 → 13 names, last `OCUI_SEARCH_7`; every name in the closed list; `ProfileEnv` = routing pairs then DNS pairs | planned |
| AC2 child env exact, §13 each (routing, dns) combination, G3 | T15 `platform::process::tests::tunnel_env_is_fixed_plus_profile` (renamed from `…_plus_routing`) | 3 routing × 3 dns cases (server; server + extra; only) × (server; custom v4; custom v4 + v6 + domains): sorted env == fixed three + expected `OCUI_*`; `OCUI_DNS_0`, `OCUI_SEARCH_9`, `INTERNAL_IP4_DNS`, `OCUI_SCRIPT`, `LANG`, `PATH` set before are gone | planned |
| AC2 through the Helper, §9b 006's child-env test | T16 `tests/tunnel_e2e.rs::child_env_is_fixed_plus_profile` (9 combinations), existing env asserts (`tunnel_e2e.rs:198`, `tunnel/tests.rs:204,1126,1371`) gain `OCUI_DNS_MODE=server` | the fake openconnect's recorded env equals the list per combination; `--script=` still the wrapper | planned |
| AC2 Helper refuses, nothing spawned, §8b through the app | T17 `tests/hostile.rs::connect_with_bad_dns_is_malformed_and_spawns_nothing` (table over `refused_dns_shapes`, `Connect` and `ProbeFingerprint`) | reply `Malformed`, connection closed, fake openconnect never started (no record file) | planned |
| AC4 no new command | T18 `ipc::message::tests::command_set_is_unchanged` (new) + the existing `KNOWN_REQUESTS.len() == 10` asserts untouched | `KNOWN_REQUESTS` equals the literal 10 names of `origin/dev`; `git diff origin/dev -- crates/core/src/ipc/message.rs` touches no `KNOWN_REQUESTS` / `Request` variant line | planned |
| AC3 custom → exact env, §13, §8 4 + 8, D12, OS states (disconnect restores) | T19 `tests/vpnc_wrapper.rs::custom_dns_sets_exactly_three_variables` (both shells) | fake sees `INTERNAL_IP4_DNS="9.9.9.9 1.1.1.1"`, `INTERNAL_IP6_DNS="2620:00fe:…:00fe"`, `CISCO_DEF_DOMAIN="corp.example eng.corp.example"` replacing gateway values; only v4 → `INTERNAL_IP6_DNS` absent though the gateway set it; only v6 → `INTERNAL_IP4_DNS` absent (D2); no domain → `CISCO_DEF_DOMAIN` absent; 4 servers + 8 domains (63-byte label, 253-byte name) pass; every other variable equals the input env minus the `OCUI_*` read; the same for each `reason` arg `pre-init`, `connect`, `disconnect`, `reconnect`, `attempt-reconnect` | planned |
| AC3 server → untouched | T20 `vpnc_wrapper.rs::server_dns_leaves_openconnect_values` (both shells) | gateway `INTERNAL_IP4_DNS`, `INTERNAL_IP6_DNS`, `CISCO_DEF_DOMAIN`, `CISCO_SPLIT_DNS` reach the fake byte-equal, and stay absent when absent | planned |
| AC3 invalid → non-zero, fake not run, §13, §8b G1b | T21 `vpnc_wrapper.rs::refused_dns_env_never_runs_vpnc_script` (table, both shells) | exit 3, stderr exactly `vpnc-wrapper: refused <NAME>\n`, no `argv` file, for: every §8b shape as `OCUI_DNS_0` and as `OCUI_SEARCH_0`; `2001:db8::1` (compressed), `2001:0DB8:…`, `240.0.0.1`, `255.255.255.255`, expanded `::1`, `::ffff:0909:0909`, `fe80:…`, `ff02:…`; `Corp.example`, `bücher.example`, 64-byte label, 254-byte name, `9.9.9.9,1`, `٩.9.9.9`, `corp.example/`; mode `""`, `Custom`, `manual`, `server `, unset; `OCUI_DNS_4` present; `OCUI_SEARCH_8` present; a gap; an empty value; `custom` with no server; `server` with `OCUI_DNS_0`; `server` with `OCUI_SEARCH_0`; duplicate servers; duplicate domains | planned |
| §9b 025's unknown-env rule, G2 | T22 `vpnc_wrapper.rs::unknown_names_and_path_are_ignored` (extended) | `OCUI_DNS_FOO`, `OCUI_SEARCH_X`, `OCUI_DNS_99` pass through unread; planted tools in `PATH` never run | planned |
| §9b 025's shell tests gain rows | T23 every existing `vpnc_wrapper.rs` case adds `OCUI_DNS_MODE=server` (not injected by the harness) | all 025 assertions unchanged and green | planned |
| §13 Settings lists via the egui state model, D4, D16 | T24 `settings_model::dns_tests::dns_section_on_the_state_model` (new file) | default `server`, lists hidden in view; `SetDnsMode(Custom)`; `AddDnsEntry(Servers)` × 4 then `add_dns_server == false` and a 5th does nothing; domains × 8 likewise; `RemoveDnsEntry` out of range does nothing; mode switch keeps rows; Save in `server` writes both lists empty even with invalid hidden rows | planned |
| AC1 field errors (Settings), D7 normalised save | T25 `dns_tests::dns_validation_errors` | `custom` + none → `(DnsServerList, "Add at least one DNS server")`; each T2 / T4 reason → its `field_text` at `DnsServer(i)` / `SearchDomain(i)`; duplicates; Save of `Corp.Example` / `bücher.example` / `2001:DB8::1` stores `corp.example` / `xn--bcher-kva.example` / `2001:db8::1` | planned |
| message filters | T26 `dns_tests::dns_messages_filtered` | the five DNS messages change nothing while busy, read-only, prompt, import sheet; rows `Text::Show`; add flags false | planned |
| §4c accessibility, Settings view | T27 `ui::settings_view::tests::dns_section_is_labelled` (kittest) | the labels of D16 exist; clicking each emits its message; a row's inline error is its AccessKit description; `DNS_HELP` shown in `custom` | planned |
| sibling: Pin, Duplicate, Save keep DNS | T28 `tests/settings_worker.rs::routing_survives_pin_duplicate_and_save` → `routing_and_dns_survive_…` | `dns()` equal after each | planned |
| sibling: Agent Connect carries DNS | T29 `tests/menu_flow.rs::connect_frame_carries_routing_and_dns` | raw frame `profile.dns` equals the stored Profile's; decoded `dns()` equal | planned |
| sibling: import (033) | T30 `import::cmdline` / `xml` existing equality rows | imported `ProfileInput.dns == DnsInput::default()` | planned |
| model `to_input` | T31 `profile::model` round trip row | `ProfileFields::parse(&f.to_input()) == f` with custom DNS | planned |
| G4 argv | T32 `openconnect::args::tests::dns_never_reaches_argv` | `build` equal for two Profiles differing only in `dns`, each `AuthInput` | planned |
| AC5 real gateway, §11 | N/A in the loop — human QA (016): custom 9.9.9.9 + `corp.example` → `scutil --dns` shows them while connected, previous config after disconnect (Known limits 3–7 state the cases where it won't) | — | N/A — needs a real gateway and root |
| §8 Known limit 2 (SIGKILL) | N/A — a Known limit, no code path | — | N/A — known limit |
| Helper command set invariant (malformed, oversize, unknown version, wrong peer) | N/A — no new or changed command; `Connect` / `ProbeFingerprint` keep their existing rows; T13 / T17 cover the changed field | — | N/A — no new command |
| no secrets | `make security` | gitleaks clean | planned |
| concurrency | N/A — no new shared state, lock or task: DNS is read from the Profile already in the `Connect`; the Settings model is single-threaded | — | N/A |
| roles | N/A — one allowed uid; another uid gets `PeerRejected` before any read (existing `hostile.rs` rows) | — | N/A |
| external failure | N/A — no new external call; a vpnc-script failure is openconnect's, unchanged | — | N/A |
| UI thread | N/A — no new I/O; Settings changes are state-model only | — | N/A |

## Threat & Probe Matrix

| probe | expected | test |
| ----- | -------- | ---- |
| Shell metacharacters (`;`, `$( )`, backticks, newline) in a server or domain through Settings, the file, the wire and the env | refused at each layer; vpnc-script not run | T2, T4, T7, T13, T17, T21 |
| Trailing newline (`8.8.8.8\n`, which `$( )` would strip) | refused at the wrapper (025's `value` keeps it) | T21 |
| IPv4-mapped / compatible IPv6 (`::ffff:9.9.9.9`) to smuggle a reserved v4 | `Reserved` in core; first group `0000` refused in the wrapper | T2, T21 |
| Broadcast / class E (`255.255.255.255`, `240.0.0.0`) | refused at each layer | T2, T21 |
| Compressed or uppercase IPv6 in the env (a bypassed Helper) | refused (only the expanded form passes) | T21 |
| Uppercase / non-ASCII domain in the env | refused (byte allow-list) | T21 |
| IDN look-alike (`ｃorp.example`, fullwidth dot) | normalised to ASCII by UTS 46, stored as such; shown as stored | T3 |
| 5th server / 9th domain / gap / empty value | refused | T5, T13, T21 |
| `server` mode with lists (hand-edited file, crafted wire) | refused (`NotSupported`) / wrapper refuses | T5, T13, T21 |
| Unknown `OCUI_DNS_*` names, planted `PATH` tools | ignored | T22 |
| DNS value reaching argv | impossible: `build` doesn't read `dns` | T32 |
| Old Agent without `dns` | `Malformed` | T13 |
| Disconnect restore uses different values than connect | the wrapper sets the same variables for every reason | T19 |
| A DNS change while connected | applies at the next `Connect` (env fixed at spawn) | Known limit 9 |

State matrix (security_sensitive): commands carrying `ProfileWire` × `dns` × Tunnel state.

| command | dns | Tunnel state | expected | test |
| ------- | --- | ------------ | -------- | ---- |
| `Connect` (password, cookie) | invalid | any | `Malformed` before the state is read; nothing spawned | T17 |
| `ProbeFingerprint` | invalid | any | `Malformed`; nothing spawned | T13, T17 |
| `Connect` | valid | Idle | spawned with the env of T16 | T16 |
| `Connect` | valid | Connected / probe running | existing `AlreadyConnected` / `Busy`, unchanged | existing tunnel tests |

## Siblings

Search: `grep -rn "routing: \|RoutingInput\|RoutingEnv\|\"routing\"" crates` (every writer and
reader of the Profile's sibling field from 025).

| sibling | same effect | covered? | test row or known limit |
| ------- | ----------- | -------- | ----------------------- |
| `ProfileStore::add`, `update`, `add_many` | write `dns` from `ProfileInput` | yes (one parse path) | T8, T11, T25 |
| `ProfileStore::duplicate` (`with_name`) | copies `dns` | yes | T28 |
| Settings worker `Pin` (`to_input()` + new pin) | must keep `dns` | yes | T28, T31 |
| Import (033) `cmdline.rs`, `xml.rs` | default `dns` | yes | T30 |
| Agent `profiles.rs` first-run store; trust model tests; `sso.rs`, `args.rs` test fixtures | default `dns` | yes (`DnsInput::default()`) | compile + existing tests |
| Agent `runtime/connect.rs`, `runtime/probe.rs`, reconnect (`ProfileWire::new`) | send `dns` | yes | T29, T13 |
| Agent SSO `--authenticate` (020) | own argv, no `--script` | unaffected: no vpnc-script | N/A — no script run |
| Helper `tunnel/start.rs`, `tunnel/probe.rs` (`process::spawn`) | env | yes (one `ProfileEnv`) | T16, T15 |
| Helper `verify()` `--version` child | own env | unaffected | N/A |
| Wrapper reasons `pre-init`, `connect`, `disconnect`, `reconnect`, `attempt-reconnect` | DNS variables | yes (same block for every reason) | T19 |
| `helper-install.sh` | copies the wrapper file | unchanged (same path) | existing install tests |

## Outbound order

The one outbound effect is the Helper's spawn. `Connect` / `ProbeFingerprint` are decoded (DNS
validated) before the Tunnel sees them; `ProfileEnv::of` and `args::build` are pure and complete
before `process::spawn`; a refusal spawns nothing (T17). The wrapper validates every routing and
DNS value before its first `export` and `exec`; a refusal runs no vpnc-script (T21). No job waits
or provider errors.

## Known limits

1. No per-domain split DNS: all names resolve through the custom servers while connected (task
   doc).
2. Correct restore on disconnect depends on vpnc-script's disconnect phase running; a SIGKILL'd
   openconnect can leave DNS changed until the next connect / disconnect (task doc).
3. (D1) Homebrew's vpnc-script applies only `INTERNAL_IP4_DNS` on macOS: IPv6 servers are stored,
   sent and passed as `INTERNAL_IP6_DNS` but not used.
4. (D2) vpnc-script changes and restores DNS only when `INTERNAL_IP4_DNS` is non-empty: `custom`
   with only IPv6 servers leaves the Mac's own DNS (and search domains) in place while connected.
5. In a split tunnel a custom server outside the Tunnel's networks is queried outside the Tunnel
   (vpnc-script adds no host route for DNS servers); a 025 `extra` route covers it.
6. vpnc-script's macOS branch gives `scutil` `d.add DomainName $CISCO_DEF_DOMAIN` unquoted, so
   with several search domains `DomainName` is what `scutil` makes of several words;
   `SearchDomains` gets them all (QA reads `scutil --dns`).
7. On disconnect vpnc-script runs `networksetup -setdnsservers <active service> Empty`, as it
   already does for the gateway's DNS: a DNS server set by hand on that service is cleared.
8. The server reserved list is closed (D5): private, CGNAT, ULA and documentation addresses are
   accepted; NAT64 `64:ff9b::/96` addresses are refused (inside `::/16`).
9. A DNS change applies at the next `Connect`; a running Tunnel (and its `Kick` reconnect) keeps
   the env it was spawned with.
10. A search domain whose last label is all digits is refused (it reads as an IPv4 address).
11. No IPC version bump (D15): an Agent older than this task gets `Malformed` on `Connect`.
12. The wrapper runs up to 14 more `printenv` processes per vpnc-script call (5 + 9 index probes
    plus the mode).

## Doc fixes

The orchestrator applies the task-doc rows; the build applies the rest.

| file:line | old | new |
| --------- | --- | --- |
| `docs/03-backlog/tasks/p02-auth-automation/026-per-profile-dns-servers-and-search-domains.md` §8 first bullet | `Only IPv6 servers on an IPv4-only tunnel → set but unreachable (the user's choice); documented in the Settings help text.` | `Only IPv6 servers → passed as INTERNAL_IP6_DNS, which Homebrew's vpnc-script does not apply on macOS, and with no IPv4 server vpnc-script changes no DNS (Known limits 3, 4); documented in the Settings help text.` (per the D1 / D2 ruling) |
| same, §8 Known limits | (two items) | add Known limits 3–8 above as items 3–8 |
| same, §2 Profile bullet | `search_domains` (0–8 domain names) | `search_domains` (0–8 domain names, used in `custom`; both lists refused non-empty in `server`) |
| `crates/core/src/profile/mod.rs:6-7` | ``(`schema_version = 3`, `[[profile]]` tables each with a `routing` table; v1 and v2 files are migrated on load, tasks 020 and 025)`` | ``(`schema_version = 4`, `[[profile]]` tables each with a `routing` and a `dns` table; v1, v2 and v3 files are migrated on load, tasks 020, 025 and 026)`` |
| `crates/core/src/profile/mod.rs:46-47` | `(1 MiB)` / `1_048_576` | `(2 MiB)` / `2_097_152` |
| `crates/core/src/profile/mod.rs:52-55` | `versions 1 and 2 are migrated … task 025).` / `= 3` | `versions 1, 2 and 3 are migrated … task 025; every v1–v3 Profile gets dns mode server with empty lists, task 026).` / `= 4` |
| `crates/core/src/profile/codec.rs:3-19` (module docs) | the v3 key lists and migration text | v4: eleven keys of `PROFILE_KEYS`, ten of `PROFILE_KEYS_V3`, …; the `dns` table and `DNS_KEYS` sentence; writing "exactly the v4 keys (`auth`, a `routing` table and a `dns` table …)" |
| `crates/core/src/profile/codec.rs:33` | `schema_version = 3` | `schema_version = 4` |
| `crates/core/src/profile/codec.rs:86-87` | `larger than 1 MiB` (doc and `#[error]`) | `larger than 2 MiB` |
| `crates/core/src/profile/codec.rs` `migrate` doc, `encode` doc (`:552`) | version 3 / v3 key text | version 4 / v4, the v3 arm |
| `crates/core/src/profile/field.rs:6-7`, `Reason::{NotSupported, Reserved, Duplicate, TooMany}` docs | routing only | add the `dns.` prefix sentence and the task 026 cases |
| `crates/core/src/ipc/wire.rs:3-9` | `required routing (task 025) …` | add `required dns (task 026), an object with exactly mode, servers, search_domains, validated by Dns::parse` |
| `crates/core/src/openconnect/mod.rs:5-6` | `` [`routing_env`]: the `OCUI_*` variables … (task 025). `` | add `dns_env` (task 026) and `profile_env` (both, in order) rows |
| `crates/core/src/openconnect/args.rs:22-24` | `the wrapper reads the Profile's routing from the OCUI_* environment` | `… the Profile's routing and DNS …` |
| `crates/helper/src/platform/process.rs:4-8`, `apply_tunnel_env` doc | `the Profile's [RoutingEnv] variables OCUI_ROUTING_MODE, OCUI_INCLUDE_<n>, OCUI_EXTRA_<n>` | `the Profile's [ProfileEnv] variables: OCUI_ROUTING_MODE, OCUI_INCLUDE_<n>, OCUI_EXTRA_<n> (task 025), OCUI_DNS_MODE, OCUI_DNS_<n>, OCUI_SEARCH_<n> (task 026)` |
| `packaging/vpnc-wrapper.sh:1-43` header | the routing-only closed lists | add the DNS names it reads, the D5 / D7 shapes, the D11 rules, the three variables D12 changes; "No other variable is read or changed, except …" extended |
| `crates/agent/src/ui/settings_view.rs:15-20` module docs | Routing section only | add the DNS section paragraph (D16 labels) |
| `crates/core/src/settings_model/form.rs:325-327` (`validate` doc) | Routing only | add the DNS section sentence (D4, D8) |
| `docs/01-technical-specs/07-coding-standards/app.md:115` | `plus the Profile's OCUI_ROUTING_MODE, OCUI_INCLUDE_<n> and OCUI_EXTRA_<n> (task 025, ocui_core::openconnect::RoutingEnv)` | `plus the Profile's OCUI_ROUTING_MODE, OCUI_INCLUDE_<n>, OCUI_EXTRA_<n> (task 025), OCUI_DNS_MODE, OCUI_DNS_<n> and OCUI_SEARCH_<n> (task 026; ocui_core::openconnect::ProfileEnv)` |
| `docs/01-technical-specs/07-coding-standards/app.md:124-125` | `(it re-validates the OCUI_* routes and runs …)` | `(it re-validates the OCUI_* routes and DNS values and runs …)` |
| `docs/01-technical-specs/05-security/threat-model.md:38-40` | `reads only OCUI_ROUTING_MODE, OCUI_INCLUDE_<n> and OCUI_EXTRA_<n> (a Profile's routes, …)` | `reads only OCUI_ROUTING_MODE, OCUI_INCLUDE_<n>, OCUI_EXTRA_<n> (a Profile's routes) and OCUI_DNS_MODE, OCUI_DNS_<n>, OCUI_SEARCH_<n> (its DNS servers and search domains, task 026), each validated in the Agent, at the Helper's decode and again in the wrapper, …` |
| `docs/01-technical-specs/01-architecture/architecture.md:45-46` | `schema_version 3; … v2 → v3 adds routing, task 025` | `schema_version 4; … v2 → v3 adds routing, task 025; v3 → v4 adds dns, task 026` |
| `docs/01-technical-specs/01-architecture/decisions/0008-own-vpnc-wrapper-not-a-user-script.md` Consequences | (no DNS) | add bullet: `Task 026 delivers the per-Profile DNS override through the same wrapper (OCUI_DNS_* variables, no new Helper command).` |

## Step-by-Step Instructions

Test first per group: write the rows, see them red, then the code.

1. `crates/core/src/profile/dns.rs` + `dns_tests.rs`: T1–T6, T12; then the types (D5–D8, D13);
   `routing.rs`: `overlaps` / `RESERVED_V4` / `RESERVED_V6` `pub(super)`; `field.rs` D13;
   `mod.rs` re-exports.
2. `model.rs`: `dns` in `ProfileInput`, `ProfileFields`, `to_input`; T31; fix every
   `ProfileInput { .. }` literal the compiler names (`DnsInput::default()`).
3. `codec.rs` + `codec_tests.rs`: T7–T10; `EntryLines`; v4 keys and migration; `mod.rs` cap and
   schema; `tests/profile_store.rs` T8, T10, T11.
4. `ipc/wire.rs`, `ipc/message.rs`, `ipc/test_fixtures.rs` (`"dns"` in the JSON fixture):
   T13, T18; `crates/helper/tests/common/mod.rs` fixture gains `dns`.
5. `openconnect/dns_env.rs`, `openconnect/profile_env.rs`, `mod.rs`: T14; `args.rs` T32.
6. Helper `platform/process.rs`, `tunnel/start.rs`, `tunnel/probe.rs`: `ProfileEnv`; T15;
   `tunnel/tests.rs` and `tests/tunnel_e2e.rs` T16; `tests/hostile.rs` T17.
7. `packaging/vpnc-wrapper.sh`: header, `check_server`, `check_domain`, `read_dns`,
   `read_search`, the mode rules, D12; `tests/vpnc_wrapper.rs` T19–T23.
8. `settings_model`: `form.rs` (fields, `FormEdit`, `FormField`, `DnsList`, `validate_dns`),
   `mod.rs` (messages, filters, `on_dns`, view flags), `text.rs` (texts, `DNS_HELP`),
   `dns_tests.rs` T24–T26.
9. Agent `ui/settings_view.rs`: `dns_section`, T27; `tests/settings_worker.rs` T28;
   `tests/menu_flow.rs` T29; import rows T30.
10. Doc fixes (non-task-doc rows); `make security`; final runs (quick list).

## Self-review

| item | result | evidence |
| ---- | ------ | -------- |
| 1 Guards and refusals | pass | G1a, G1b, G2, G3, G4 each have threat line, closed allow-list, default branch and unknown-construct rows; every §8b shape is a T2 / T4 / T13 / T17 / T21 row with its exact refusal (`Reason`, `Malformed`, exit 3 + stderr line) |
| 2 Kinds | pass | closed lists: `DnsMode` {server, custom} (else `NotInList`); server families {IPv4, IPv6} (else `BadFormat`); reserved D5 list (else accepted, Known limit 8); domain bytes {a-z, 0-9, -, .} (else `BadFormat`); wrapper reasons — the DNS block ignores `reason` (searched vpnc-script `case "$reason"`: pre-init, connect, disconnect, attempt-reconnect, reconnect) |
| 3 Locks | N/A — no lock, no shared rows; the store's existing save path is unchanged |
| 4 Tests | pass | every AC (AC1 T5/T7/T8/T25, AC2 T13–T17, AC3 T19–T21, AC4 T18, AC5 QA), §8 (4 + 8 → T14, T19; IPv6 → T19 + Known limits 3–4; limits 1–2 N/A), §8b (T2, T4, T13, T17, T21), §9b (T16, T22, T23, T8), §13 lines (T8, T2/T4/T13/T17/T21, T15/T16, T19–T21, T18, T1–T5 + T24–T26) have rows |
| 5 Known limits | pass | `grep -n "INTERNAL_IP4_DNS\|INTERNAL_IP6_DNS\|CISCO_DEF_DOMAIN\|CISCO_SPLIT_DNS\|networksetup" /opt/homebrew/etc/vpnc/vpnc-script` → lines 630–745, 945, 1061, 1126 give Known limits 3–7; D14 numbers from 025's T9 (1 004 100 bytes); task-doc §8 rows in Doc fixes |
| 6 Siblings | pass | `grep -rn "routing: \|RoutingInput\|RoutingEnv\|\"routing\"" crates` → 16 files (import `cmdline.rs`, ipc fixtures and `message.rs`, `args.rs`, `sso.rs`, trust and settings tests, `profile_store.rs`, helper `common`, `hostile.rs`, `tunnel_e2e.rs`, `process.rs`, `start.rs`, `probe.rs`, `tunnel/tests.rs`, `menu_flow.rs`); each is a Siblings row or a compile-only fixture |
| 7 Doc fixes | pass | `grep -rn "OCUI_ROUTING_MODE\|RoutingEnv" --exclude-dir=dev-done` (wrapper header, `routing_env.rs`, `process.rs`, `app.md:115`, `threat-model.md:38`); `grep -rn "schema_version = 3\|schema_version 3\|1 MiB"` (`profile/mod.rs`, `codec.rs:5,33,86-87,552`, `architecture.md:45`); `grep -n "routing" crates/core/src/ipc/wire.rs crates/core/src/openconnect/{mod,args}.rs`; ADR 0008; each hit is a row |
| 8 Outbound order | pass | spawn after decode and pure env/argv build (T17); wrapper validates before first `export` (T21) |
| 9 Stale text | pass | no "open decision" text; D1 / D2 marked "needs a ruling" by design; no other language's test idioms; no contract commit (this project has none) |
