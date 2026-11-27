# 025 — development plan

Task: [Desktop] Per-Profile split tunnel and extra routes through the app's own vpnc-script
wrapper · branch `task/025-per-profile-split-tunnel-and-extra-routes-through-the-apps-own-vpnc-script-wrapper`
· run: quick · security_sensitive · plan review: yes.

## Decisions for plan review

The task doc leaves these open, or the current code forces a choice. _Built_ is what the build
does unless plan review rules otherwise.

| # | Question | Built | Alternative | Where it bites | Tests |
| --- | --- | --- | --- | --- | --- |
| D1 | `profiles.toml` shape of `routing` | A `routing` sub-table per Profile (`[profile.routing]`, or the same table inline) with the closed keys `mode` (string), `include`, `extra` (arrays of strings). In v3 each of the four is optional: absent `routing` / `mode` = `server`, absent list = empty. The encoder always writes all three. | Flat keys `routing_mode`, `routing_include`, `routing_extra` | codec | T5, T6 |
| D2 | `include` while `mode = "server"` | Refused in the file and on the wire (`routing.include` / `NotSupported`). Settings keeps the typed list in the form while it is open (switching back shows it); a Save in `server` mode writes `include = []`. | Keep `include` stored in `server` mode and only ignore it | core `Routing`, Settings `validate` | T3, T30 |
| D3 | Duplicates | Refused within a list and across the two lists (one network in `include` and `extra`), reported on the later entry (include first, then extra) as `Duplicate`. Overlap that is not equality is accepted (§8). | Duplicates only within one list | `Routing::parse`, wrapper | T3, T23 |
| D4 | "loopback, link-local, multicast, unspecified" as a rule | Refused when the network **overlaps** (contains or is contained in) one of the closed reserved list: IPv4 `0.0.0.0/8`, `127.0.0.0/8`, `169.254.0.0/16`, `224.0.0.0/4`; IPv6 `::/16` (covers `::`, `::1`, IPv4-mapped `::ffff:0:0/96` and IPv4-compatible), `fe80::/10`, `ff00::/8` → `Reserved`. Two CIDRs overlap iff their addresses agree on the shorter prefix. `0.0.0.0/0` and `::/0` are refused by the prefix range first (`OutOfRange`). Not on the list, so accepted: `240.0.0.0/4`, `255.255.255.255/32`, `100.64.0.0/10`, ULA `fc00::/7` (Known limit 9). | Containment only (would accept `169.0.0.0/8`, which holds link-local) | `Cidr::parse`, wrapper | T2, T23 |
| D5 | "canonical form" | The text equals `format!("{addr}/{len}")` of Rust std's own parse (`Ipv4Addr` / `Ipv6Addr` `FromStr` + `Display`: dotted decimal without leading zeros; RFC 5952 lowercase compressed IPv6) and the prefix is digits without a leading zero. Anything else → `NotCanonical` (parsed but not in that form) or `BadFormat` (not parsed). Length cap 43 bytes (the longest canonical value, `ffff:…:ffff/128`) checked first → `TooLong`. | Normalise silently in the Settings form | `Cidr::parse` | T1, T2 |
| D6 | The value format the Helper puts in `OCUI_INCLUDE_<n>` / `OCUI_EXTRA_<n>` | IPv4: the canonical text. IPv6: the fully expanded form, 8 groups of 4 lowercase hex digits joined by `:`, then `/len` (fixed width), so the wrapper re-validates IPv6 by fixed glob patterns and arithmetic instead of `::` expansion in shell. The wrapper refuses a compressed IPv6 value. | Canonical compressed IPv6 in env (the wrapper would need a `::` expander in POSIX sh) | `RoutingEnv`, wrapper | T4, T23 |
| D7 | How the wrapper names the pinned vpnc-script ("absolute path") | From its own `$0`: `$0` must start with `/`, hold only `A-Z a-z 0-9 / . _ -` and end in `vpnc-wrapper`; the script is `${0%vpnc-wrapper}vpnc-script`. In production openconnect runs `/bin/sh -c <--script value>`, so `$0` is the pinned wrapper path and the script is the pinned `VPNC_SCRIPT` beside it in the directory `verify()` checks; in tests the wrapper is copied next to a fake. A `$0` outside the rule → refuse. | A hard-coded path written into the wrapper at install (`sed` over a root script) | wrapper, `paths` | T13, T25 |
| D8 | What the wrapper does per mode | `only`: unsets the server's `CISCO_SPLIT_INC_<i>_{ADDR,MASK,MASKLEN,PROTOCOL,SPORT,DPORT}` for `i < CISCO_SPLIT_INC` and `CISCO_IPV6_SPLIT_INC_<i>_{ADDR,MASKLEN}` likewise; sets `CISCO_SPLIT_INC` = the IPv4 entries (include, then extra; `0` when none) with `_ADDR`, `_MASK` (dotted), `_MASKLEN`; sets `CISCO_IPV6_SPLIT_INC` and its entries only when the gateway gave IPv6 (`INTERNAL_IP6_ADDRESS` or `INTERNAL_IP6_NETMASK` non-empty), else leaves no `CISCO_IPV6_SPLIT_INC*` at all (§8: IPv6 entries skipped). `server`: when the server's `CISCO_SPLIT_INC` is set (split tunnel) the IPv4 extras are appended at its end and the count raised; when it is unset (full tunnel: the default route already covers every extra) nothing changes; the same for IPv6 with `CISCO_IPV6_SPLIT_INC` and the IPv6 rule above. `CISCO_SPLIT_EXC*` is never touched (Out of Scope). It runs the same for every `reason` (pre-init, connect, disconnect, reconnect, attempt-reconnect), so disconnect removes the same routes connect added. | Add the gateway's DNS servers as /32 includes in `only` mode (not in the AC list; DNS is 026) | wrapper | T20–T22 |
| D9 | Reading `OCUI_*_<n>` without `eval` | `/usr/bin/printenv NAME` per index `0..=64` for each list (`v=$(/usr/bin/printenv "$n"; echo x)`, then the `x` and exactly one `\n` stripped, so a value's own trailing newline survives to be refused). Present indices must be a contiguous run from 0; index 64 present → refuse (more than 64); a gap → refuse. Before reading anything: `set -eu`, `set -f`, `IFS` set to space-tab-newline, `PATH=/usr/bin:/bin:/usr/sbin:/sbin` exported. Every `OCUI_*` the wrapper reads is unset before `exec`; names it doesn't read are neither read nor changed. | Parse one `env` dump (values could inject lines) | wrapper | T23, T24 |
| D10 | Env of the fingerprint probe (013) | The same builder as `Connect` (one spawn path): fixed three variables plus the Profile's `OCUI_*`. The probe never reaches a vpnc-script run. | `PATH`-only for the probe | Helper `process::spawn` | T19 |
| D11 | IPC protocol version | Stays `2`: the Agent and the Helper ship and install together (013, 014, 018 changed the command set under version 2); `routing` is a required key, so an older Agent's `Connect` gets `Malformed`. | Bump to 3 | `ipc` | T10 |
| D12 | Where install reads the wrapper | `packaging/vpnc-wrapper.sh` next to `helper-install.sh` (`${BASH_SOURCE[0]%/*}/vpnc-wrapper.sh`, realpath'd): must be a regular file, not a symlink, else exit 2 before any change; staged into the install's private temp dir with the openconnect copies; installed with 005's `install_pinned` (root:wheel 0755, `chmod -N`). No new option. | A `--wrapper-src` option from the Makefile | `helper-install.sh` | T28, T29 |
| D13 | `verify()` order and handle | openconnect, vpnc-script, vpnc-wrapper (all file checks before `--version`); `PinnedFile::VpncWrapper` (label `vpnc_wrapper`); `Verified::vpnc_wrapper()`; `verify_in(dir)` checks `<dir>/vpnc-wrapper`; `FakeDir` writes a `vpnc-wrapper` (`#!/bin/sh\nexit 0`). | — | Helper `platform/openconnect.rs`, `ocui-test-support` | T15 |
| D14 | Field and reason names | `Field::{Routing, RoutingMode, RoutingInclude, RoutingExtra}`: `key()` `routing`, `mode`, `include`, `extra` (as written in the file); `Display` `routing`, `routing.mode`, `routing.include`, `routing.extra`. New `Reason::{HostBits, Reserved, NotCanonical, Duplicate, TooMany}`. | Index in `FieldError` | `profile/field.rs` | T2, T3 |
| D15 | ADR | `0008-own-vpnc-wrapper-not-a-user-script.md` (3 sentences): §F13's per-Profile vpnc-script path is delivered as a fixed root-owned wrapper fed validated `OCUI_*` variables, because any user-chosen script runs as root; rejected: a user script path, `vpn-slice`. | No ADR (task doc already says it) | docs | N/A |
| D16 | `MAX_FILE_BYTES` (1 MiB) with routing | Unchanged. Estimate for 100 largest Profiles each with 2 × 64 longest IPv6 entries: 1,004,100 bytes < 1,048,576. T9 asserts it; if T9 shows otherwise the build stops and asks (no silent cap change). | Raise to 2 MiB | codec | T9 |
| D17 | Settings layout | A `Routing` section under the existing rows: a radio group (`Use the server's routes` / `Only these networks`), the `include` list editor shown only in `only` mode, the `extra` editor (`Also route these networks`) always. Each row: a text field and `Remove`; one `Add network` per list, off at 64 rows. Errors under the row and as the field's AccessKit description. | Show `include` disabled in `server` mode | Settings model + view | T30–T32 |
| D18 | Wrapper refusal | `exit 3` with one stderr line `vpnc-wrapper: refused <NAME>` (the variable name or `$0`, never a value); the vpnc-script is not run. | Other exit codes | wrapper | T23 |

## Architecture & Design

### Core (OS-neutral, `ocui-core`)

- `profile/routing.rs` (new):
  - `Cidr` — private enum `V4 { addr: Ipv4Addr, len: u8 }` / `V6 { addr: Ipv6Addr, len: u8 }`;
    only constructor `Cidr::parse(&str) -> Result<Cidr, Reason>` (D4, D5). Steps, in order:
    empty → `Empty`; > 43 bytes → `TooLong`; exactly one `/` else `BadFormat`; prefix
    `[1-9][0-9]*` (≤ 3 digits) else `BadFormat`; address `contains(':')` → `Ipv6Addr::from_str`,
    else `Ipv4Addr::from_str`; parse error → `BadFormat` (the default branch: whatever neither
    std parser accepts); prefix outside 8–32 / 16–128 → `OutOfRange`; host bits set → `HostBits`;
    text ≠ `format!("{addr}/{len}")` → `NotCanonical`; overlaps a `RESERVED_V4` / `RESERVED_V6`
    entry → `Reserved`. `Display` = canonical text; `env_value()` = D6 format; `Debug` = `Cidr(v4|v6)`
    (no address: a network range is not logged).
  - `RoutingMode` — `Server` (default) | `Only`; `as_str`, `TryFrom<&str>` (exact `server` /
    `only`, else `NotInList`).
  - `Routing` — private fields `mode`, `include: Vec<Cidr>`, `extra: Vec<Cidr>`; only constructor
    `Routing::parse(&RoutingInput) -> Result<Routing, FieldError>`: mode, then each list: > 64 →
    `TooMany` (checked before parsing entries), each entry `Cidr::parse`, duplicates (D3); `only` +
    empty include → (`RoutingInclude`, `Empty`); `server` + non-empty include → (`RoutingInclude`,
    `NotSupported`). `Routing::default()` = server, empty. `MAX_ROUTES = 64`.
  - `RoutingInput { mode: Option<String>, include: Vec<String>, extra: Vec<String> }` (raw);
    `Debug` prints mode and the two counts only.
- `profile/model.rs`: `ProfileInput.routing: RoutingInput`; `ProfileFields.routing: Routing`
  (parsed last, after `server_fingerprint`); `routing()` getter; `to_input()` writes it back.
- `profile/field.rs`: D14.
- `profile/codec.rs`: `SCHEMA_VERSION = 3`; `PROFILE_KEYS` (v3, 10 keys = v2 + `routing`),
  `PROFILE_KEYS_V2` (9), `PROFILE_KEYS_V1` (8); `migrate`: 3 / 2 / 1 arms, every other version
  refused. `decode_profile`: the `routing` value must be a table (`WrongType{Routing}` else), its
  keys from the closed list `mode`, `include`, `extra` (`UnknownKey` else), `mode` a string,
  `include` / `extra` arrays whose items are strings (`WrongType` at the item's line else);
  `Invalid` errors from `Routing::parse` carry the line of the refused entry (or of the key for
  `mode` / list-level reasons). `encode`: `Record.routing: RoutingRecord { mode, include, extra }`.
- `ipc/wire.rs`: `RawProfileWire.routing: RawRouting { mode: String, include: Vec<String>,
  extra: Vec<String> }`, required, `deny_unknown_fields`; decoded through `ProfileFields::parse`
  (so through `Routing::parse`); a refusal → `InvalidProfile` → `Malformed`.
- `openconnect/paths.rs`: `VPNC_WRAPPER = "/Library/PrivilegedHelperTools/<bundle id>.vpnc-wrapper"`.
- `openconnect/args.rs`: `--script=` is pushed by one call, `valued(Flag::Script, VPNC_WRAPPER)`;
  no parameter reaches it (Guard 3).
- `openconnect/pin.rs`: `PinnedFile::VpncWrapper` (`vpnc_wrapper`).
- `openconnect/routing_env.rs` (new): `RoutingEnv` — private `Vec<(String, String)>`; only
  constructor `RoutingEnv::of(&Routing)`: `("OCUI_ROUTING_MODE", "server"|"only")`, then
  `OCUI_INCLUDE_<i>` (only mode) and `OCUI_EXTRA_<i>`, `i` from 0, values `Cidr::env_value()`;
  `iter()`. Names are built from three fixed prefixes and an index `< 64` (Guard 4).
- `settings_model`: `Fields` gains `routing_mode`, `include: Vec<String>`, `extra: Vec<String>`;
  `FormEdit` gains `include` / `extra` as `Vec<Text<'a>>` (editable under the same `fields` flag);
  `SettingsMsg::{SetRoutingMode(RoutingMode), AddNetwork(RouteList), RemoveNetwork(RouteList, usize)}`
  (`RouteList::{Include, Extra}`), placed in the four filter tables like `SetProtocol` (blocked
  while busy, read-only, a prompt or the import sheet is open). `AddNetwork` at 64 rows and
  `RemoveNetwork` with an index out of range do nothing. `FormField::{IncludeList, Include(usize),
  Extra(usize)}`; `validate` adds the routing checks (D2, D3) with texts from `field_text`;
  `SettingsView` gains `routing_mode`, `add_include`, `add_extra` flags.

### Helper (`crates/helper`)

- `platform/openconnect.rs`: D13.
- `platform/process.rs`: `apply_tunnel_env(cmd, &RoutingEnv)`: `env_clear`, the three fixed
  variables, then each `RoutingEnv` pair; `spawn(verified, argv, env: &RoutingEnv, mode)`.
- `tunnel/start.rs` and `tunnel/probe.rs`: `RoutingEnv::of(profile.fields().routing())` passed to
  `spawn` (D10).

### Wrapper (`packaging/vpnc-wrapper.sh`, POSIX `sh`, run as root by openconnect)

`#!/bin/sh`; `set -eu`; `set -f`; fixed `IFS` and `PATH`; the `$0` rule (D7); read mode and lists
(D9); validate each value (Guard 1, wrapper layer); apply D8; `unset` the `OCUI_*` it read;
`exec "$script" "$@"`. No `eval`, no command from `PATH` (absolute `/usr/bin/printenv` only), no
temp files. About 200 lines.

### Install (`packaging/helper-install.sh`)

`paths()` gains `OC_WRAPPER=$HELPER_DIR/$BUNDLE_ID.vpnc-wrapper`; `stage_openconnect` stages the
wrapper (D12); `do_install` adds `install_pinned "$STAGE/vpnc-wrapper" "$OC_WRAPPER"`;
`do_uninstall` adds `remove_file "$OC_WRAPPER"`. Header comment updated.

### Agent (`crates/agent`)

- `ui/settings_view.rs`: the Routing section (D17).
- `runtime/connect.rs`, `runtime/probe.rs`: unchanged code; `ProfileWire::new(profile)` now
  carries `routing`.
- `runtime/settings_worker.rs`: unchanged code; `Save`'s input, `Pin`'s `to_input()` and
  `Duplicate` carry `routing` through.

### Threads

Unchanged: core is pure; the Settings model runs on the main thread; the Helper's env is built on
its Tunnel task before `spawn`; the wrapper runs in openconnect's child.

### IPC

`Connect` and `ProbeFingerprint`: `profile.routing = {"mode": "server"|"only", "include": [..],
"extra": [..]}`, all three keys required, no other key.

## Guards

| guard | mechanism | invariant | threat line | allow-list (closed) | default branch / unknown-construct test |
| --- | --- | --- | --- | --- | --- |
| G1a CIDR, Agent and Helper types | by construction: `Cidr`, `Routing` have private fields and one constructor each; `ProfileFields` and `ProfileWire` reach them only through `Routing::parse`; the check reads std's parsed address, never text patterns | every stored or wired route is a canonical IPv4 /8–/32 or IPv6 /16–/128 network, host bits zero, not overlapping the reserved list, ≤ 64 per list, no duplicates | protects against a Profile value reaching a root script as code and against routing everything or reserved ranges through the Tunnel; not against a user listing a network they didn't mean (their choice) | IPv4 / IPv6 values std parses, whose text is their std `Display`, prefix in range, not reserved | std parse failure → `BadFormat` (`Cidr::parse`'s `Err` arm); T2 rows with constructs defined in the test (`１０.0.0.0/8`, `10.0.0.0%en0/8`, `0x0a.0.0.0/8`, `10.0.0.0/8/8`) |
| G1b CIDR, wrapper | `case` globs over a closed character set, then arithmetic per octet / group (no regex over source; this is the input check of the shell itself) | every `OCUI_*_<n>` value is D6-shaped, canonical, in range, host bits zero, not reserved, not repeated | protects the root vpnc-script against a value from a bypassed Helper; not against a swapped wrapper (G2) | IPv4 `d.d.d.d/len` (no leading zero, octet ≤ 255, len 8–32); IPv6 8 × `[0-9a-f]{4}` `/len` (len 16–128) | every `case` ends in `*) refuse`; T23 rows include shapes no rule names (`10.0.0.0/8,1`, `٠.0.0.0/8`) |
| G2a wrapper file | `verify()` → `check_pinned_path` (005/020), D13 | the wrapper the Helper names is root-owned, regular, not group/world-writable, no ACL, in a root-owned dir | protects against a swapped wrapper; not against root itself replacing it | the 005 pin rule's pass list | `check_pinned` refuses anything not on its pass list (existing default); T15 |
| G2b wrapper env and script | the wrapper reads exactly `OCUI_ROUTING_MODE`, `OCUI_INCLUDE_0..64`, `OCUI_EXTRA_0..64`; resets `PATH`/`IFS`; runs only `${0%vpnc-wrapper}vpnc-script` under the D7 rule | no variable outside the list changes what runs; vpnc-script is the sibling of the pinned wrapper | protects against `OCUI_SCRIPT`, a `PATH` override and a relative or renamed `$0`; not against openconnect's own variables (passed through to vpnc-script as before) | the listed names; `$0` absolute, `[A-Za-z0-9/._-]`, suffix `vpnc-wrapper` | `$0` not matching → refuse (T25); unknown names unread (T24 with a fake `printenv` and `route` on the injected `PATH` that write a marker) |
| G3 argv `--script=` | by construction: `args::build` pushes `--script=` once, from the constant `VPNC_WRAPPER` | `--script=` names the wrapper and nothing else | protects against a Profile or wire value choosing a root script; not against a changed binary (G2a) | `--script=<VPNC_WRAPPER>` | no parameter of `build` reaches the token; T12 over every field combination × `AuthInput::ALL` × routing variants |
| G4 child env | by construction: `apply_tunnel_env(cmd, &RoutingEnv)` clears the env; `RoutingEnv` only from `&Routing` | openconnect's env is exactly `PATH`, `STDBUF1`, `LC_ALL` plus `OCUI_ROUTING_MODE` and the Profile's `OCUI_INCLUDE_<i>` / `OCUI_EXTRA_<i>` | protects against the Helper's own env or a wire value adding names; not against openconnect adding its own (it sets the vpnc-script variables) | those names | `env_clear` first; T16 sets `OCUI_SCRIPT`, `LANG` on the command before `apply_tunnel_env` → absent |
| G5 install source | D12 | install copies only `packaging/vpnc-wrapper.sh` of the checkout the script sits in | protects against a symlink or a directory planted at the source; not against an edited checkout (the developer's own tree) | a regular, non-symlink file at that path | missing / symlink / directory → exit 2, tree unchanged (T29) |

## Test Table

| source | test | red → green assertion | status |
| --- | --- | --- | --- |
| §13 core CIDR rule, AC1, §8b G1 boundaries | T1 `profile::routing::tests::canonical_cidrs_accepted` | `10.0.0.0/8`, `10.1.0.0/16`, `192.168.1.0/24`, `8.8.8.8/32`, `223.0.0.0/8`, `2001:db8::/32`, `2001:db8::1/128`, `fd00::/16`, `fec0::/16` → `Ok`, `to_string()` == input; both prefix ends per family accepted (`/8`, `/32`, `/16`, `/128`) | planned |
| §8b G1 every shape (Agent type), AC1 | T2 `profile::routing::tests::refused_cidr_shapes` (table) | `10.0.0.0/8; rm -rf /`, `$(id)`, `` `id` ``, `10.0.0.0/\n8`, `10.0.0.0/8\n` → `BadFormat`; `10.0.0.1/8` → `HostBits`; `0.0.0.0/0`, `::/0`, `10.0.0.0/7`, `10.0.0.0/33`, `224.0.0.0/4`, `fe80::/10`, `2001::/15`, `2001:db8::/129` → `OutOfRange`; `127.0.0.0/8`, `169.254.0.0/16`, `169.0.0.0/8`, `169.254.1.0/24`, `0.0.0.0/8`, `224.0.0.0/8`, `239.0.0.0/8`, `::/16`, `::1/128`, `::/128`, `fe80::/16`, `febf::/16`, `ff00::/16`, `ff02::/16`, `::ffff:0.0.0.0/96` → `Reserved`; `::ffff:0:0/96`, `2001:DB8::/32`, `2001:0db8::/32` → `NotCanonical`; `010.0.0.0/8`, `10.0.0.0/08`, `10.0.0.0`, `/8`, `10.0.0.0/8/8`, `１０.0.0.0/8`, `10.0.0.0%en0/8`, `0x0a.0.0.0/8` → `BadFormat`; `""` → `Empty`; 44-byte value → `TooLong` | planned |
| AC1 refusals, §8 overlap, §8 server + extra | T3 `profile::routing::tests::routing_parse_rules` | mode `server`/`only` ok; `Only`, `""`, `all` → (`RoutingMode`, `NotInList`); `only` + `[]` → (`RoutingInclude`, `Empty`); `server` + 1 include → (`RoutingInclude`, `NotSupported`); 64 includes ok, 65 → `TooMany`; 64 / 65 extras likewise; duplicate in include, in extra, across include/extra → `Duplicate` on the later list; `10.0.0.0/8` + `10.1.0.0/16` ok; `server` + 2 extras ok | planned |
| AC4 env closed list (core) | T4 `openconnect::routing_env::tests::env_closed_list` | default → `[OCUI_ROUTING_MODE=server]`; server + `[172.16.0.0/12]` → mode + `OCUI_EXTRA_0`; only + `[10.0.0.0/8, 2001:db8::/32]` + `[192.168.1.0/24]` → exact 4 pairs, IPv6 value `2001:0db8:0000:0000:0000:0000:0000:0000/32`; 64 entries → last name `OCUI_INCLUDE_63`; every name is the mode name or prefix + index < 64 | planned |
| AC1 v2 → v3 migration, §13, §9b | T5 `codec_tests::v2_loads_with_server_routing_and_encodes_v3`, `codec_tests::v1_loads_with_password_auth_and_encodes_v3` (renamed), `tests/profile_store.rs::v2_file_is_saved_back_as_v3` | a 2-Profile v2 text decodes with `routing() == Routing::default()`; after `update` the file starts `schema_version = 3` and holds a `routing` table with `mode = "server"`, `include = []`, `extra = []` per Profile; v1 → same | planned |
| codec key rules | T6 `codec_tests::v3_routing_key_rules`, `codec_tests::schema_version_other_than_1_2_3_is_refused` (renamed) | v3: absent `routing` → default; `routing = "x"` → `WrongType{Routing}`; `exclude = []` inside → `UnknownKey`; `mode = 1` → `WrongType{RoutingMode}`; `include = "10.0.0.0/8"` → `WrongType{RoutingInclude}`; `include = ["10.0.0.0/8", 1]` → `WrongType` at the item's line; a bad entry on line N → `Invalid{line: N, field: RoutingInclude, reason}`; v2 or v1 with `routing` → `UnknownKey`; versions 0, 4, `i64::MAX` refused | planned |
| §8b G1 in the file, no values in errors | T7 `codec_tests::routing_errors_hold_no_value` | each T2 shape in a v3 file → `Invalid` whose `Display` / `Debug` hold none of the shape's text | planned |
| §13 failing migration | T8 `tests/profile_store.rs::v2_file_with_routing_is_read_only_and_untouched` | v2 + `routing` → store `ReadOnly`; `add`/`update`/`delete` refused; bytes and mtime unchanged | planned |
| file cap (D16), proptest | T9 `codec_tests::largest_allowed_list_fits_in_the_cap` (extended), `encode_decode_round_trip` (routing strategy) | 100 largest Profiles, each `only` with 64 + 64 distinct `/128` IPv6 of 8 full groups → text < `MAX_FILE_BYTES`, decodes equal; proptest round trip over both modes and 0–3 entries | planned |
| AC2 wire, §8b G1 (Helper decode) | T10 `ipc::wire::tests::routing_on_the_wire`, `ipc::message::tests::connect_refused_shapes` (extended) | round trip equal; `routing` missing, `routing.exclude` present, `mode` missing, each T2 shape in `include` and `extra`, 65 entries, `server` + include, `only` + `[]` → `decode_request` == `Err(Malformed)` for `Connect` (password and cookie) and `ProbeFingerprint` | planned |
| Outbound order, frame bound | T11 `runtime::sso_tests::largest_cookie_frame_fits` (extended) | largest Profile + max routing (64 + 64 longest IPv6) + 4096-byte cookie encodes to ≤ `MAX_FRAME_LEN` | planned |
| AC3, §13 argv, G3 | T12 `openconnect::args::tests::every_field_combination_matches_the_token_list` (expected `--script=` now the wrapper), `args::tests::script_is_always_the_wrapper` | over every field combination × `AuthInput::ALL` × routing {default, only+include+extra}: exactly one token starts `--script=`, it equals `--script=/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui.vpnc-wrapper`; no token contains `vpnc-script`; argv identical across routing variants | planned |
| D7 path rule | T13 `openconnect::paths::tests::pinned_paths` (extended) | `VPNC_WRAPPER` value; ends with `vpnc-wrapper`; `VPNC_WRAPPER.strip_suffix("vpnc-wrapper") + "vpnc-script" == VPNC_SCRIPT`; charset rule holds | planned |
| pin label | T14 `openconnect::pin::tests` label row | `PinnedFile::VpncWrapper.to_string() == "vpnc_wrapper"` | planned |
| AC7 verify, §13, §8b G2 | T15 `platform::openconnect_tests::refused_wrapper_shapes_run_nothing` (table) + `vpnc_wrapper_passes_and_is_returned` | wrapper symlink → `Symlink`; 0775 → `Writable`; 0757 → `Writable`; ACL entry → `Acl`; missing → `Missing`; directory → `NotRegular`: each `VerifyError::Pin{file: VpncWrapper, ..}`, the fake's marker absent; passing → `v.vpnc_wrapper() == <dir>/vpnc-wrapper`. User-owned (owner ≠ required): a wrapper owned by another uid beside an openconnect copy the required uid owns needs root to plant, so (as for 005's vpnc-script) that row is the pure rule's `NotRootOwned` row in `ocui_core::openconnect::pin`'s table, which `check_file` applies unchanged to `PinnedFile::VpncWrapper` | planned |
| AC4 child env, §13, G4 | T16 `platform::process::tests::tunnel_env_is_fixed_plus_routing` | `/usr/bin/env` under `apply_tunnel_env(cmd, &RoutingEnv::of(r))` with `OCUI_SCRIPT=x`, `LANG=de` set first → output lines sorted == fixed three + the `RoutingEnv` pairs, for default / server+extra / only+include+extra | planned |
| AC4 through the Helper, §13 per case | T17 `tests/tunnel_e2e.rs::child_env_is_fixed_plus_routing` (parametrized), existing env asserts updated | fake openconnect's `env_without_coverage()` == `[LC_ALL=C, OCUI_ROUTING_MODE=server, PATH=…, STDBUF1=L]` for a default Profile; with `OCUI_EXTRA_0` for server+extra; with `OCUI_INCLUDE_0`, `OCUI_INCLUDE_1` (IPv6 expanded), `OCUI_EXTRA_0` for only; argv holds `--script=<VPNC_WRAPPER>` | planned |
| AC2 Helper refuses, nothing spawned, §8b through the app | T18 `tests/hostile.rs::connect_with_bad_routing_is_malformed_and_spawns_nothing` (table) | each T10 shape over a real socket → reply `Error{Malformed}`, connection closed; the fake's `records/` empty; a fresh connection's `Ping` → `Pong` | planned |
| D10 probe env | T19 `tunnel::tests` probe row (extended) | probe child env == fixed three + the Profile's `OCUI_*` | planned |
| AC5 wrapper `only`, §13 | T20 `tests/vpnc_wrapper.rs::only_mode_sets_exactly_the_lists` | server env `CISCO_SPLIT_INC=5` + entries 0–4, `INTERNAL_IP4_ADDRESS` set; `OCUI_ROUTING_MODE=only`, `OCUI_INCLUDE_0=10.0.0.0/8`, `OCUI_INCLUDE_1=192.168.1.0/24`, `OCUI_EXTRA_0=172.16.0.0/12`; argv `a b`, `c`: fake's recorded env has `CISCO_SPLIT_INC=3`, `_0_ADDR=10.0.0.0 _0_MASK=255.0.0.0 _0_MASKLEN=8`, `_1_… 255.255.255.0 24`, `_2_… 255.240.0.0 12`, no `_3_*`/`_4_*`, no `OCUI_*`, `PATH` fixed, `reason` unchanged; recorded argv == `["a b", "c"]` | planned |
| AC5 server mode, §8 server + extra | T21 `vpnc_wrapper.rs::server_mode_appends_extras_to_a_split_list_only` | server `CISCO_SPLIT_INC=2` + 2 extras → 4, entries 0–1 byte-equal to the server's; no `CISCO_SPLIT_INC` + 2 extras → still none (full tunnel); no extras → env equal to the input minus `OCUI_*`, with fixed `PATH` | planned |
| §8 IPv6 without IPv6, AC5 IPv6 | T22 `vpnc_wrapper.rs::ipv6_entries_only_with_gateway_ipv6` | with `INTERNAL_IP6_ADDRESS`: `CISCO_IPV6_SPLIT_INC=1`, `_0_ADDR=2001:0db8:0000:…`, `_0_MASKLEN=32`; without: no `CISCO_IPV6_SPLIT_INC*` at all; `only` with IPv6 includes only → `CISCO_SPLIT_INC=0` | planned |
| AC6, §13 invalid → non-zero, §8b G1 (wrapper), G1b | T23 `vpnc_wrapper.rs::refused_env_never_runs_vpnc_script` (table) | each T2 shape in env format, in `OCUI_INCLUDE_0` and in `OCUI_EXTRA_0`; the IPv6 compressed `2001:db8::/32`; `OCUI_ROUTING_MODE` unset / `""` / `Only` / `all`; 65 includes (`_0`–`_64`); a gap (`_0`, `_2`); `only` with no include; `server` with an include; a value with a trailing `\n`; a duplicate; server `CISCO_SPLIT_INC=1;id`; `10.0.0.0/8,1`; `٠.0.0.0/8` → exit 3, stderr one line `vpnc-wrapper: refused <NAME>` holding no value, fake's record absent | planned |
| §13 unknown names ignored, §8b G2 env | T24 `vpnc_wrapper.rs::unknown_names_and_path_are_ignored` | valid env + `OCUI_SCRIPT=<tmp>/evil.sh`, `OCUI_FOO=1`, `PATH=<tmp>/evilbin` (holding `printenv`, `route`, `sh` that write `<tmp>/pwned`): fake ran, `PATH` it saw is fixed, `<tmp>/pwned` absent, `evil.sh` not run | planned |
| D7 `$0` rule, §8b G2 | T25 `vpnc_wrapper.rs::dollar_zero_rule` | run by relative path; copied as `<tmp>/x.vpnc-wrapper2`; as `<tmp>/a b/x.vpnc-wrapper` → exit 3, fake not run; `<tmp>/x.vpnc-wrapper` + `<tmp>/x.vpnc-script` → fake ran | planned |
| POSIX `sh` (§10) | T26 every T20–T25 case runs under `/bin/sh -c <path>` (openconnect's call) and `/bin/dash <path>` | same results under both | planned |
| AC7 install / uninstall, §13 | T28 `install_script.rs` `install_copies_openconnect_and_vpnc_script` (+ wrapper), `assert_installed_tree` (+ wrapper), `uninstall_removes_exactly_five_paths` → six, `dry_run_changes_nothing_and_prints_every_write` (+ wrapper lines), `install_leaves_no_acl_on_any_path_it_writes` (+ wrapper), `uninstall_handles_odd_shapes_at_the_pinned_copies` (+ wrapper: symlink unlinked, directory left with exit 1) | installed wrapper bytes == `packaging/vpnc-wrapper.sh`, mode 0755 (root:wheel in the root test), no ACL; uninstall removes it | planned |
| G5 | T29 `install_script.rs::install_refuses_a_bad_wrapper_source` | the script copied with a missing / symlinked / directory `vpnc-wrapper.sh` beside it → exit 2, message, tree snapshot unchanged | planned |
| §13 Settings list editor (egui state model), AC1 field errors | T30 `settings_model::routing_tests` (new file) | Select an `only` Profile → fields filled; `SetRoutingMode`, `AddNetwork`, `RemoveNetwork` change buffers and `is_dirty`; Add at 64 ignored, `view.add_include == false`; Remove index 99 ignored; validate: bad entry 1 → `(Include(1), text)`, `only` + 0 rows → `(IncludeList, "Add at least one network")`, duplicate → on the later row, empty row → `Required`; Save in `server` mode → `Job::Save` input `include == []`; Save `only` → exact `RoutingInput`; Revert restores the lists | planned |
| message filters | T31 `settings_model::routing_tests::routing_messages_filtered` | each of the 3 messages in busy / read-only / prompt / sheet → buffers unchanged | planned |
| §4c accessibility, Settings view | T32 `ui::settings_view::tests::routing_section_is_labelled` (kittest) | nodes `Routing: Use the server's routes`, `Routing: Only these networks`; `Only these networks, network 1` text field with `Remove network 1 from Only these networks`; `Add network to Also route these networks`; an invalid row's node description == its error text; clicks emit the 3 messages | planned |
| siblings: Pin, Duplicate, Save keep routing | T33 `tests/settings_worker.rs::routing_survives_pin_duplicate_and_save` | `Job::Pin` on an `only` Profile → stored `routing` unchanged; `Duplicate` → copy's `routing` equal; `Save` writes the form's routing | planned |
| sibling: Agent Connect carries routing | T34 `tests/menu_flow.rs::connect_frame_carries_routing` | the fake Helper's `Connect` frame `profile.routing` == the stored Profile's (only + lists) | planned |
| sibling: import (033) | T35 `import::tests` row | an imported Profile has `routing() == Routing::default()` | planned |
| AC8 real gateway, §11 | N/A in the loop — human QA (016): `only` 10/8 → `netstat -rn` 10/8 via utun only; extra added; disconnect removes them; a wrapper refusal (hand-edited `OCUI` not reachable → covered by T23) | N/A — needs a real gateway, human-run | N/A — human QA |
| invariants: no personal data in logs | T36 `profile::routing::tests::debug_holds_no_network` | `Debug` of `Cidr`, `Routing`, `RoutingInput`, `ProfileInput`, `ProfileWire` holds no route text | planned |
| invariants: no secrets | `make security` | exit 0 | planned |
| concurrency | N/A — no new shared state, lock or task: routing is read from the Profile already in the `Connect`; the Settings model is single-threaded | N/A | N/A — no concurrency in the change |
| roles | N/A — one allowed uid; another uid gets `PeerRejected` before any read (existing `hostile.rs` rows, unchanged) | N/A | N/A — no new role |

## Threat & Probe Matrix

| probe | expected | test |
| --- | --- | --- |
| Shell metacharacters in a route (`;`, `$( )`, backticks, newline) through Settings, the file, the wire and the env | refused at each layer; vpnc-script not run | T2, T7, T10, T18, T23 |
| `0.0.0.0/0` / `::/0` / IPv4-mapped wildcard to route everything | refused at each layer | T2, T10, T23 |
| 65 entries; a gap in the env indices | refused | T3, T10, T23 |
| `OCUI_SCRIPT`, `PATH` override, renamed or relative wrapper | ignored / refused | T24, T25 |
| Wrapper swapped (symlink, user-owned, 0775, ACL) | `verify()` refuses, nothing runs | T15 |
| argv `--script=` from a Profile field | impossible: constant only | T12 |
| Old Agent without `routing` | `Malformed` | T10 |
| Value with a trailing newline (command substitution would strip it) | refused | T23 |
| Server pushes a non-numeric `CISCO_SPLIT_INC` | refused (exit 3) | T23 |
| A route change while connected | applies at the next `Connect` (the child's env is fixed at spawn); `Kick` reuses the old env | Known limit 13 |

State matrix (security_sensitive): commands carrying `ProfileWire` × routing × Tunnel state.

| command | routing | Tunnel state | expected | test |
| --- | --- | --- | --- | --- |
| `Connect` (password, cookie) | invalid | any | `Malformed` before the state is read; nothing spawned | T18 |
| `ProbeFingerprint` | invalid | any | `Malformed`; nothing spawned | T10, T18 |
| `Connect` | valid | Idle | spawned with the env of T17 | T17 |
| `Connect` | valid | Connected / probe running | existing `AlreadyConnected` / `Busy`, unchanged (routing plays no part) | existing tunnel tests |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `ProfileStore::add`, `update`, `add_many` | write `routing` from `ProfileInput` | yes (one parse path) | T5, T30 |
| `ProfileStore::duplicate` (`with_name`) | copies `routing` | yes | T33 |
| Settings worker `Pin` (`to_input()` + new pin) | must keep `routing` | yes | T33 |
| Import (033) `add_many` of `ProfileInput` | default routing | yes | T35 |
| Agent `profiles.rs` first-run store | default routing | yes (`..ProfileInput::default()`) | T5 |
| Agent `runtime/connect.rs`, `runtime/probe.rs` (`ProfileWire::new`) | send `routing` | yes | T34, T10 |
| Agent SSO `--authenticate` (020, `openconnect/sso.rs`) | own argv, no `--script` | unaffected: no vpnc-script run | N/A — argv has no `--script` (020 T8) |
| Helper `tunnel/start.rs`, `tunnel/probe.rs` (`process::spawn`) | env | yes (one `spawn`) | T17, T19 |
| Helper `verify()` `--version` child | own env (`PATH=/usr/bin:/bin`) | unaffected: no script | N/A |
| `helper-install.sh` install / uninstall / dry-run | the pinned-path closed list | yes | T28, T29 |

## Outbound order

The one outbound effect is the Helper's spawn. `Connect` / `ProbeFingerprint` are decoded (routing
validated) before the Tunnel sees them; `RoutingEnv::of` and `args::build` are pure and complete
before `process::spawn`; a refusal spawns nothing (T18). The wrapper validates every value before
its first `export`/`exec` and refuses with no vpnc-script run (T23). No job waits or provider
errors.

## Known limits

1. `vpn-slice` and other user scripts aren't supported: a user-chosen script would run as root.
2. Excludes aren't supported (`CISCO_SPLIT_EXC*` from the server is passed through untouched in
   both modes).
3. The wrapper depends on vpnc-script's `CISCO_SPLIT_INC*` / `CISCO_IPV6_SPLIT_INC*` variables
   (stable in Homebrew's vpnc-script).
4. In `only` mode the gateway's DNS servers go through the Tunnel only when an `include` entry
   covers them (DNS is 026).
5. In `server` mode on a full tunnel (no `CISCO_SPLIT_INC` from the server) extras are not added:
   the default route already sends them through the Tunnel, unless a server exclude covers them.
6. Fail closed relies on openconnect treating a non-zero vpnc-script exit at `pre-init` /
   `connect` as fatal (openconnect 9.x; not verified here): checked in QA (016).
7. A wrapper refusal at `disconnect` would skip vpnc-script's route cleanup; the wrapper's checks
   read the same `OCUI_*` and server values as at `connect`, so a run that passed `connect` passes
   `disconnect`.
8. IPv6 entries are used only when the gateway assigned IPv6 (`INTERNAL_IP6_ADDRESS` /
   `INTERNAL_IP6_NETMASK`); otherwise the wrapper drops them.
9. The reserved list is closed (D4); `240.0.0.0/4`, `255.255.255.255/32`, CGNAT and ULA ranges are
   accepted.
10. `only` with no IPv4 entry sets `CISCO_SPLIT_INC=0`, which vpnc-script's macOS DNS branch
    answers with `OverridePrimary` (the VPN's DNS becomes primary).
11. The wrapper finds vpnc-script from its own `$0` (D7): the sibling in the verified directory.
12. The wrapper runs up to 130 `printenv` processes per vpnc-script call.
13. A routing change applies at the next `Connect`; a running Tunnel (and its `Kick` reconnect)
    keeps the env it was spawned with.
14. No IPC version bump (D11): an Agent older than this task gets `Malformed` on `Connect`.

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| `crates/core/src/profile/mod.rs:6-7` | `(\`schema_version = 2\`, \`[[profile]]\` tables; v1 files are migrated on load, task 020)` | `(\`schema_version = 3\`, \`[[profile]]\` tables with a \`routing\` sub-table; v1 and v2 files are migrated on load, tasks 020 and 025)` |
| `crates/core/src/profile/mod.rs:44-45` | `The \`schema_version\` this build writes (and reads as is); version 1 is migrated on load (every Profile gets \`auth = "password"\`, task 020).` | `… version 1 is migrated on load (every Profile gets \`auth = "password"\`, task 020), and versions 1 and 2 get \`routing\` mode \`server\` with empty lists (task 025).` |
| `crates/core/src/profile/codec.rs:4-7, 13` | `nine keys of [\`PROFILE_KEYS\`] (\`schema_version = 2\`) or the eight of [\`PROFILE_KEYS_V1\`] …` / `Writing serialises a private struct holding exactly the v2 keys` | the ten v3 keys, the nine v2 keys, the eight v1 keys, the `routing` sub-table's closed keys (`mode`, `include`, `extra`); "exactly the v3 keys" |
| `crates/core/src/profile/codec.rs` `encode` doc | `\`schema_version = 2\`` | `\`schema_version = 3\`` and "a `routing` table on every Profile" |
| `crates/core/src/openconnect/args.rs:10` | `--script=<pinned vpnc-script>` | `--script=<pinned vpnc-wrapper>` (and a sentence: the wrapper runs the pinned vpnc-script, task 025) |
| `crates/core/src/openconnect/mod.rs:4` | `[\`paths\`]: the two pinned, root-owned files` | `the three pinned, root-owned files (openconnect, vpnc-script, vpnc-wrapper)`; add `routing_env` line |
| `crates/core/src/openconnect/paths.rs:1` | `The pinned paths: root-owned copies made by \`make helper-install\`` | `… copies and the vpnc-wrapper made by …` |
| `crates/core/src/openconnect/pin.rs:1` | `(the openconnect or vpnc-script copy)` | `(the openconnect copy, the vpnc-script copy or the vpnc-wrapper)` |
| `crates/core/src/ipc/wire.rs:1-9` | the key list without `routing` | adds required `routing` (`mode`, `include`, `extra`; `deny_unknown_fields`) |
| `crates/helper/src/platform/openconnect.rs:1-4, 35, 101, 131, 157` | `both pinned files`, `for the openconnect copy, then the vpnc-script copy`, `openconnect or vpnc_script`, `and .vpnc-script`, `the two files \`<dir>/openconnect\` and \`<dir>/vpnc-script\`` | three files, the wrapper last; label list adds `vpnc_wrapper`; `<dir>/vpnc-wrapper` |
| `crates/helper/src/platform/process.rs:3-7, 46-58` | `(exactly \`PATH=\`…, \`STDBUF1=L\` …, and \`LC_ALL=C\` …)`, `openconnect's whole environment: this one variable`, `The only other variable` | the three fixed variables plus the Profile's `OCUI_*` from `RoutingEnv` (task 025) |
| `crates/helper/src/cli.rs:36` | `verify \`<dir>/openconnect\` and \`<dir>/vpnc-script\`` | `… \`<dir>/vpnc-script\` and \`<dir>/vpnc-wrapper\`` |
| `crates/test-support/src/fake.rs:134` | `with the fake as \`openconnect\` (0755) and a \`vpnc-script\`` | `… a \`vpnc-script\` and a \`vpnc-wrapper\`` |
| `docs/01-technical-specs/07-coding-standards/app.md:115` | `openconnect runs with an empty environment plus \`PATH=/usr/bin:/bin:/usr/sbin:/sbin\`, \`STDBUF1=L\` and \`LC_ALL=C\` (task 018: …)` | `… and \`LC_ALL=C\` (task 018: …), plus the Profile's \`OCUI_ROUTING_MODE\`, \`OCUI_INCLUDE_<n>\`, \`OCUI_EXTRA_<n>\` (task 025)` |
| `docs/01-technical-specs/07-coding-standards/app.md:122` | `\`/Library/PrivilegedHelperTools/<bundle id>.{openconnect,vpnc-script}\`` | `\`….{openconnect,vpnc-script,vpnc-wrapper}\``; add: `--script=` always names the wrapper, which runs the pinned vpnc-script (task 025) |
| `docs/01-technical-specs/07-coding-standards/app.md:178` | `(verifies \`<dir>/openconnect\` and \`<dir>/vpnc-script\` …)` | `(verifies \`<dir>/openconnect\`, \`<dir>/vpnc-script\` and \`<dir>/vpnc-wrapper\` …)` |
| `docs/01-technical-specs/01-architecture/architecture.md:45` | `(schema_version 2; the v1 → v2 migration adds \`auth\`, task 020)` | `(schema_version 3; the v1 → v2 migration adds \`auth\`, task 020; v2 → v3 adds \`routing\`, task 025)` |
| `docs/01-technical-specs/05-security/threat-model.md` _Entry points_ | — | add: `vpnc-wrapper (task 025): run as root by openconnect; reads only OCUI_ROUTING_MODE / OCUI_INCLUDE_<n> / OCUI_EXTRA_<n>, re-validated` |
| `docs/01-technical-specs/05-security/threat-model.md` _Elevation of privilege_ row | `pinned and checked openconnect path` | `pinned and checked openconnect, vpnc-script and vpnc-wrapper paths; routes validated in the Agent, the Helper and the wrapper` |
| `docs/01-technical-specs/01-architecture/decisions/0008-own-vpnc-wrapper-not-a-user-script.md` | — | new (D15) |
| `README.md:64` | `removes the binary, the openconnect and vpnc-script copies, the plist …` | `removes the binary, the openconnect and vpnc-script copies, the vpnc-wrapper, the plist …` |
| `README.md:73` (table) | — | add row `/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui.vpnc-wrapper` (copy of `packaging/vpnc-wrapper.sh`) · root:wheel 0755 |
| `README.md:84` | `or its vpnc-script is missing.` | `its vpnc-script is missing, or \`packaging/vpnc-wrapper.sh\` is missing or not a regular file.` |
| `packaging/helper-install.sh:9-13, 18-19, 36-45, 299 (remove_file comment)` | path list, ACL list, exit-2 list, `BIN, OC_BIN, OC_SCRIPT or PLIST` | add the wrapper path, its ACL removal, the wrapper-source refusal, `OC_WRAPPER` |
| `Makefile:150, 156` | `copy Homebrew's openconnect (v9.x) and vpnc-script to their pinned paths` / `remove its binary, plist, openconnect and vpnc-script copies` | add `and packaging/vpnc-wrapper.sh` / `, the vpnc-wrapper` |
| task doc §2 bullet "Helper (006)" | `(the only additions to its fixed \`PATH\`-only env)` | `(the only additions to its fixed env: \`PATH\`, \`STDBUF1=L\`, \`LC_ALL=C\`)` |
| task doc §6 AC4, §13 line 3, §9b bullet 3 | `exactly \`PATH\` plus the \`OCUI_*\`` / `\`PATH\` + the \`OCUI_*\`` / `from "only PATH"` | `exactly \`PATH\`, \`STDBUF1=L\`, \`LC_ALL=C\` plus the \`OCUI_*\`` / same / `from "the three fixed variables"` |
| task doc §2 CIDR rule | `refused: \`0.0.0.0/0\`, \`::/0\`, loopback, link-local, multicast, unspecified, duplicates` | `refused: a prefix outside the range (so \`0.0.0.0/0\`, \`::/0\`), a network overlapping 0.0.0.0/8, 127.0.0.0/8, 169.254.0.0/16, 224.0.0.0/4, ::/16, fe80::/10 or ff00::/8 (closed list), duplicates within or across the lists` |
| task doc §8 Known limits | items 1–3 | add plan items 4–14 |
| `crates/core/src/settings_model/mod.rs:9-14` (filter table) | message lists | add `SetRoutingMode`, `AddNetwork`, `RemoveNetwork` to the blocked columns |

## Step-by-Step Instructions

1. Core tests first (red): T1–T4, T36 in `profile/routing.rs` / `openconnect/routing_env.rs`;
   T5–T9 in `codec_tests.rs` and `tests/profile_store.rs`; T10 in `wire.rs` / `message.rs`;
   T12–T14; T30, T31 in `settings_model/routing_tests.rs`; T35.
2. Core code: `Reason`/`Field` (D14); `profile/routing.rs`; `ProfileInput`/`ProfileFields`
   `routing` (add `routing: RoutingInput::default()` to struct literals that list every field);
   codec v3; wire; `paths::VPNC_WRAPPER`; `args.rs` script token; `PinnedFile::VpncWrapper`;
   `routing_env.rs`; settings model (fields, messages, filters, validate, view flags, texts).
3. `packaging/vpnc-wrapper.sh`; `crates/helper/tests/vpnc_wrapper.rs` (T20–T26): the test copies
   the wrapper to a temp dir as `x.vpnc-wrapper` (0755) beside a fake `x.vpnc-script` that writes
   each of `"$@"` on its own line to `<dir>/argv` and `/usr/bin/env` to `<dir>/env` (paths from
   its own `$0`; accepted test values hold no newline, and the newline cases are refused before
   the fake runs).
4. Helper: `verify` (D13) + T15; `process.rs` env + T16; `start.rs`/`probe.rs`; T17–T19;
   `ocui-test-support` `FakeDir` wrapper file.
5. `helper-install.sh` + T28, T29.
6. Agent: `settings_view.rs` Routing section + T32; T11, T33, T34.
7. Docs: every _Doc fixes_ row except the task doc's (orchestrator's), ADR 0008.
8. Quick-run checks per `AGENT-RULES.md` _Run level_: lint, format, types on touched files and the
   tests of changed files through `make x`, `make security`; `node scripts/claims-scan.mjs`.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1a–G5 each have a threat line, a closed allow-list, a refusing default and the exact refusal: `Reason` per T2 row; `Malformed` (T10, T18); `exit 3` + one stderr line (T23–T25); `VerifyError::Pin{VpncWrapper, ..}` → `OpenconnectUnavailable{Pin}` (T15); install exit 2 (T29); each §8b shape is a T2 / T23 / T15 / T24 / T12 row |
| 2 Kinds | pass | closed lists: `RoutingMode` (2, else `NotInList`), reserved ranges (7, D4), `Reason` additions (5), `Field` additions (4), `PinnedFile` (3), env names (3 shapes), wrapper `case` arms (each ends `*) refuse`), `SettingsMsg` additions (3) placed in the four exhaustive filter `match`es, `FormField` additions (3), `RouteList` (2). §8b's "IPv4-mapped IPv6 wildcard" is in D4 (`::/16`) and T2/T23 |
| 3 Locks | N/A | no lock added or changed; the Helper's Tunnel task and the Settings model are unchanged single owners |
| 4 Tests | pass | AC1–AC8 → T1–T3, T5–T9, T30 / T10, T18 / T12 / T16, T17 / T20–T22 / T23 / T15, T28 / QA row; §8 items → T3 (overlap, server + extra), T22 (IPv6), known limits; §8b → G1 (T2, T10, T18, T23), G2 (T15, T24, T25), G3 (T12); §9b → T5/T8 (001/020), T12/T15/T28 (005), T16/T17 (006), T30–T32 (011); §13 lines 1–6 → T5, T2, T10, T23 / T12 / T16, T17 / T20–T24 / T15, T28 / T1–T3, T30. Siblings → T33–T35 |
| 5 Known limits | pass | 14 items; uncovered kinds (D4 ranges not listed), the unverified openconnect behaviour (6), the DNS gap (4); the task-doc §8 Doc fixes row adds items 4–14 |
| 6 Siblings | pass | searches: `grep -rn 'ProfileWire::new' crates/*/src` (connect.rs, probe.rs + tests); `grep -rn 'process::spawn(\|Command::new(' crates/helper/src crates/agent/src` (start.rs, probe.rs, verify's `--version`, sso.rs); `grep -rn 'to_input()' crates/*/src` (settings_worker Pin, wire, sso tests); `grep -rn 'ProfileInput {' crates` (73 literals: compile-checked); store writers in `profile/store.rs` (`add`, `update`, `delete`, `duplicate`, `add_many`); each is a _Siblings_ row |
| 7 Doc fixes | pass | searches: `grep -rn -i 'vpnc\|PATH=/usr/bin\|STDBUF\|schema_version\|routing\|split tunnel' docs/01-technical-specs docs/README.md README.md`; `grep -rn 'VPNC_SCRIPT\|vpnc-script\|vpnc_script' crates packaging Makefile README.md`; `grep -rn 'schema_version = 2\|SCHEMA_VERSION' crates`; task doc `grep -n 'PATH' …025-*.md`; each hit that the change makes false is a row |
| 8 Outbound order | pass | validation before spawn (decode), argv and env pure before `spawn`, a refusal spawns nothing (T18); wrapper validates before `exec` (T23) |
| 9 Stale text | pass | no open decision (D1–D18 each have _Built_); round 1; Rust and POSIX-sh idioms only; no contract commit in this project |
