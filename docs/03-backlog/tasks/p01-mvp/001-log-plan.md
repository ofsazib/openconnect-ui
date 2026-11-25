# 001 — development plan

run: quick · round 1 · mode: build · plan review: yes · branch `task/001-profile-model-and-profiles-toml-store`

## Versions (looked up 2026-11-25, `cargo search`)

| Crate | Version | Where | Licence | Why |
| --- | --- | --- | --- | --- |
| `toml` | 1.2.3 (already in the workspace) | `ocui-core` normal dep (was build/dev only) | MIT OR Apache-2.0 | parse to the spanned `toml::de::DeTable` (line numbers, value-free errors); write the file |
| `uuid` | 1.29.3, `default-features = false, features = ["std", "v4"]` | workspace dep → `ocui-core` | MIT OR Apache-2.0 | Profile id (v4), parse/print |
| `idna` | 1.1.0 (default features) | workspace dep → `ocui-core` | MIT OR Apache-2.0 (+ ICU crates: Unicode-3.0) | IDN host → punycode (UTS 46, STD3 rules) |

All three are on the `deny.toml` licence allow-list; `cargo deny check` runs as a probe (P14).

## Decisions taken in this plan (for the plan review to confirm)

| # | Question the task doc leaves open | Decision | Why |
| --- | --- | --- | --- |
| D1 | `options` a sub-table or flat keys? | Flat: `reconnect_timeout_secs` and `server_fingerprint` are keys of the `[[profile]]` table; in Rust they sit in `Profile.options: ProfileOptions { reconnect_timeout_secs }` and `Profile.server_fingerprint`. A `[profile.options]` table is an unknown key → refused. | §4c names only `schema_version` and `[[profile]]`; flat keeps every key at one depth, so one closed key list per table. |
| D2 | Codec mechanism: serde `deny_unknown_fields` (AC 1) vs. something that names line and field with no values | The codec parses to `toml::de::DeTable` (spanned keys and values) and walks it against closed key lists; the default branch refuses. serde `Deserialize` is not used for loading. | serde/toml error messages carry the offending value (`invalid type: integer \`1\``) and the source snippet; the AC forbids values in errors. Doc fix row DF1. |
| D3 | `protocol` "default" | `protocol` key absent in the file → `anyconnect`; the API's `ProfileInput.protocol: Option<String>` with `None` → `anyconnect`. Saves always write `protocol`. | §6 "anyconnect (default)". |
| D4 | Empty `auth_group = ""` | Refused (`Empty`); "no auth group" is the absent key / `None`. | "absent or ≤ 128 chars": absent has one spelling. |
| D5 | Module path | `ocui_core::profile` (task §2) with submodules; architecture.md lists Profile under `domain/` → doc fix DF4. | The task names the path; `ipc` already sits at the crate root. |
| D6 | Home directory | `std::env::var_os("HOME")` in `agent::platform::macos` (task §4c `$HOME/Library/Application Support`); no `directories` crate → doc fix DF3 (app.md names it). | One less dependency; the task names `$HOME`. |
| D7 | Existing directory with a wider mode | The Agent sets it to 0700 (it must be a real directory, not a symlink; else refused). | AC "mode 0600 in a 0700 directory". |
| D8 | Agent start-up | `main` (menu-bar path only, not `--ping-helper`) opens the store before the event loop starts and logs `profiles_loaded count=N` or `profiles_load_failed error=<value-free Display>`; the store is not yet used (009/011). | §2 "opens the store"; §11 QA "start the Agent … the error is logged with the field name only". |

## Architecture & Design

### `ocui-core` (OS-neutral; std + serde, serde_json, thiserror, toml, uuid, idna; no async, no OS crate)

`crates/core/src/profile/` (`pub mod profile;` in `lib.rs`):

| File | Items |
| --- | --- |
| `mod.rs` | re-exports; `MAX_PROFILES = 100`, `MAX_FILE_BYTES = 1_048_576`, `FILE_NAME = "profiles.toml"`, `SCHEMA_VERSION = 1` |
| `field.rs` | `Field` (closed enum, `Display` = the TOML key: `schema_version`, `profile`, `id`, `name`, `server_url`, `protocol`, `username`, `auth_group`, `reconnect_timeout_secs`, `server_fingerprint`); `Reason` (closed: `Empty`, `TooLong`, `ControlChar`, `Whitespace`, `LeadingDash`, `NotUnique`, `NotInList`, `OutOfRange`, `BadFormat`, `Scheme`, `UserInfo`, `Query`, `Fragment`, `EmptyHost`, `BadHost`, `UnclosedBracket`, `BadPort`, `BadPath`); `FieldError { field, reason }` (`thiserror`, Display `field \`<key>\`: <reason>`) |
| `text.rs` | `ProfileName` (1–64 chars, no `char::is_control`), `Username` (1–256 chars, no control, no leading `-`), `AuthGroup` (1–128 chars, same rules); private inner `String`; only constructor `TryFrom<&str>`; `as_str()`; hand-written `Debug` printing `ProfileName(<redacted>)`; no `Display`, no `Deserialize`. `ProfileName::key()` = `to_lowercase()` for uniqueness. |
| `server_url.rs` | `ServerUrl` (private `String`, always `https://…`), `TryFrom<&str>` = the parser below; `as_str()`; redacted `Debug`. |
| `protocol.rs` | `Protocol` enum (`Anyconnect` default, `Gp`, `Pulse`, `Nc`, `F5`, `Fortinet`, `Array`), `as_str()`, `TryFrom<&str>` exact lowercase match, the `_` arm → `NotInList`. |
| `options.rs` | `ReconnectTimeout(u16)` 10..=3600 (`TryFrom<i64>`), `Fingerprint` (`pin-sha256:` + 43 chars of `A-Za-z0-9+/` + `=`, the 43rd char's value `% 4 == 0` (canonical encoding of 32 bytes)), `ProfileOptions { reconnect_timeout_secs: Option<ReconnectTimeout> }`. |
| `model.rs` | `ProfileId(Uuid)` (`Display` hyphenated lowercase; `parse` = `Uuid::parse_str` + `get_version_num() == 4` + `to_string() == input`, so only the canonical v4 form passes); `ProfileInput` (raw: `name`, `server_url`, `protocol: Option<String>`, `username`, `auth_group: Option<String>`, `reconnect_timeout_secs: Option<i64>`, `server_fingerprint: Option<String>`; redacted `Debug`); `ProfileFields` (typed; `ProfileFields::parse(&ProfileInput) -> Result<Self, FieldError>`, the one validation path for file and API); `Profile { id, fields }` with getters, `PartialEq`, redacted `Debug` (prints id only). No `pub` field bypasses a parser. |
| `codec.rs` | `decode(bytes: &[u8]) -> Result<Vec<Profile>, LoadError>`; `encode(&[Profile]) -> String`; `LoadError` (below); `migrate(version, &DeTable)`: `1` → walk; the `_` arm → `UnsupportedSchemaVersion`. |
| `store.rs` (`#[cfg(unix)]`) | `ProfileStore` and `StoreError` (below); atomic write. |

**Server URL parser** (closed grammar; every step that does not match its allow-list refuses):

1. Raw input > 2048 bytes → `TooLong` (before any other work).
2. Any `char::is_control` → `ControlChar`; any `char::is_whitespace` → `Whitespace`; starts with `-` → `LeadingDash`.
3. Contains `://` → the part before must equal `https` (ASCII case-insensitive) else `Scheme`; else the whole input is the authority + path (bare form).
4. `?` anywhere → `Query`; `#` anywhere → `Fragment`.
5. Authority = up to the first `/`; path = the rest. `@` in the authority → `UserInfo`. Empty authority or empty host → `EmptyHost`.
6. Authority starting `[`: up to `]` else `UnclosedBracket`; inside → `std::net::Ipv6Addr::from_str` else `BadHost` (zone ids refused by std); after `]` empty or `:port` else `BadHost`; stored `[<Ipv6Addr Display>]`.
7. Otherwise more than one `:` → `BadHost` (`::1` unbracketed); `host[:port]`.
8. Host: `Ipv4Addr::from_str` ok → IPv4 (std refuses leading zeros); else last label all ASCII digits → `BadHost`; else `idna::domain_to_ascii_cow(host, AsciiDenyList::STD3)` (error → `BadHost`), then a closed LDH check on the ASCII result: labels 1–63 of `[a-z0-9-]`, no label starting or ending with `-`, total ≤ 253 (`idna::uts46::verify_dns_length(_, false)`, so a trailing dot is refused); anything else → `BadHost`.
9. Port: 1–5 ASCII digits, value 1..=65535, else `BadPort`; stored as plain decimal.
10. Path: empty or starts with `/`; each byte in `A-Z a-z 0-9 - . _ ~ /` or `%` + 2 hex digits; else `BadPath`.
11. Stored = `https://` + host + `:port`? + path; stored length > 2048 → `TooLong`.

**`LoadError`** (`#[non_exhaustive]`, `thiserror`; holds no string taken from the file except `key` below):
`TooLarge`, `Io(io::ErrorKind)`, `NotRegularFile`, `NotUtf8 { line }`, `Syntax { line: Option<usize> }`,
`MissingSchemaVersion`, `UnsupportedSchemaVersion { line }`, `UnknownKey { line, key: Option<String> }`
(`key` = the key when it is 1–32 chars of `[A-Za-z0-9_-]`, else `None`), `WrongType { line, field }`,
`MissingField { line, field }`, `Invalid { line, id: Option<ProfileId>, field, reason }`,
`DuplicateId { line, id }`, `DuplicateName { line, id }`, `TooManyProfiles`.
`line` = 1 + the count of `\n` before the span start (key span for unknown keys, value span for values,
table span for a missing field). Display: `profiles.toml line <n>: field \`<key>\`: <reason>`.

**Codec walk** (`decode`): bytes > 1 MiB → `TooLarge`; `str::from_utf8` else `NotUtf8`;
`DeTable::parse` else `Syntax` (span → line; the toml message is dropped; duplicate keys and nesting
deeper than toml's limit of 80 land here); no keys at all → `Ok(vec![])`; `schema_version` missing →
`MissingSchemaVersion`, not an integer → `WrongType`, then `migrate` (only `1`); top-level keys ⊆
`{schema_version, profile}` else `UnknownKey`; `profile` absent → zero, else an array whose items
are all tables else `WrongType{profile}`; more than 100 items → `TooManyProfiles`; per item: keys ⊆
the 8 profile keys else `UnknownKey`; each value's TOML type (strings; `reconnect_timeout_secs`
integer) else `WrongType`; required `id`, `name`, `server_url`, `username` else `MissingField`;
`ProfileId::parse` / `ProfileFields::parse` errors → `Invalid{line of that value}`; then duplicate
id → `DuplicateId`, duplicate `name.key()` → `DuplicateName`.

**`encode`**: a private `#[derive(Serialize)]` `FileDoc { schema_version: u32, profile: Vec<Record> }`
with `Record` holding exactly the 8 keys (options `skip_serializing_if = "Option::is_none"`), through
`toml::to_string`. The written keys are the struct's fields (by construction).

**`ProfileStore`** (`#[cfg(unix)]`; all methods synchronous, `&mut self` for writes):

- `open(dir: &Path) -> Self` — reads `dir/profiles.toml`: `metadata` (follows symlinks) must be a
  regular file (`NotRegularFile`, so a FIFO never blocks the open), missing → zero Profiles,
  `File::open` + `take(MAX + 1)` read (a growing or special file stays bounded) → `decode`.
  State: `Writable { profiles }` or `ReadOnly { error: LoadError }`.
- `load_error() -> Option<&LoadError>`, `reload(&mut self) -> Result<(), &LoadError>` (success → `Writable`).
- `list() -> &[Profile]` (empty when read-only), `get(id) -> Option<&Profile>`.
- `add(&ProfileInput) -> Result<ProfileId, StoreError>`, `update(id, &ProfileInput)`,
  `delete(id)`, `duplicate(id) -> Result<ProfileId, StoreError>`.
- Each write: `ReadOnly` arm → `StoreError::ReadOnly` before any I/O; build the new `Vec` (parse,
  uniqueness, cap); `write_atomic(encode(&new))`; only on `Ok` replace the in-memory list.
- `StoreError` (`#[non_exhaustive]`): `ReadOnly`, `Invalid(FieldError)` (incl. `name`/`NotUnique`),
  `TooManyProfiles`, `NotFound(ProfileId)`, `Io(io::ErrorKind)`. No path in any error (the home
  path holds the macOS user name).
- `write_atomic(dir, bytes)`: remove `dir/.profiles.toml.tmp` if present (`remove_file` removes a
  symlink, not its target); `OpenOptions::new().write(true).create_new(true).mode(0o600)` (O_EXCL:
  never follows a planted link); `set_permissions(0o600)` (umask-proof); `write_all`; `sync_all`;
  `rename` → `profiles.toml`; open `dir` and `sync_all`. Failure before the rename → remove the temp
  file (best effort), return `Io`, memory unchanged. Dir-fsync failure after the rename → memory
  takes the new list (it is what the file holds) and `Io` is returned.
- Fault injection: a `#[cfg(test)]` field `fail_at: Option<SaveStage>` (`AfterTempWrite`,
  `AfterTempSync`, `Rename`, `DirSync`) checked at each stage; not compiled in release.
- Duplicate name: `"<base> copy"`, then `"<base> copy 2"`, `"<base> copy 3"` … the first whose
  `key()` is free; `base` = the source name cut (on a char boundary) to `64 − suffix chars`. At most
  101 candidates (≤ 100 Profiles), so the loop is bounded.

### `agent`

- `platform/macos.rs`: `app_support_dir() -> Result<PathBuf, HomeError>` =
  `app_support_from_home(std::env::var_os("HOME").as_deref())` — `HOME` unset, empty or not
  absolute → `HomeError`; else `<HOME>/Library/Application Support`. Re-exported from `platform/mod.rs`.
- `profiles.rs` (new, OS-neutral, `pub`): `profile_dir(app_support: &Path) -> PathBuf`
  (`join(ocui_core::BUNDLE_ID)`); `ensure_private_dir(dir) -> io::Result<()>`
  (`symlink_metadata`: missing → `DirBuilder::new().mode(0o700).create`; a real directory → mode set
  to 0700 when it differs; a symlink or non-directory → `ErrorKind::NotADirectory`); `open_store(app_support)
  -> Result<ProfileStore, OpenError>`; `log_outcome(&Result<ProfileStore, OpenError>)` — `tracing::info!(event
  = "profiles_loaded", count)` / `tracing::error!(event = "profiles_load_failed", error = %e)`.
- `main.rs`: menu-bar path only: `let profiles = platform::app_support_dir().map_err(..).and_then(open_store);
  log_outcome(&profiles);` before `tray::run` (start-up, before the event loop; the file is ≤ 1 MiB).
- Threads: everything above is synchronous; in this task it runs once on the main thread before the
  event loop starts. 009/011 call the store off the UI thread (task §4c).
- IPC: none; `ocui_core::ipc` untouched.

## Guards

| Guard | Mechanism | Invariant | Threat line | Closed allow-list | Default branch (refusal) | Test |
| --- | --- | --- | --- | --- | --- | --- |
| G1 field newtypes | by construction: private inner, the only constructor is `TryFrom`, no `Deserialize` | A `Profile` holds only values that passed their parser | Protects 005/006 from values that skipped validation; not a malicious local user (they own the file) | §6 rules per field | constructor returns `FieldError{field, reason}` | T01–T07 |
| G2 `ServerUrl` parser | parsed: std `Ipv4Addr`/`Ipv6Addr`, `idna` UTS 46 + closed LDH/path byte lists | stored URL is `https://` + LDH/IPv4/[IPv6] host + optional port + path of `[A-Za-z0-9-._~/]`/`%XX` | Injection into openconnect argv (005) via flags, schemes, userinfo, whitespace; not a valid URL to a wrong host (KL2) | grammar steps 1–11 | each step's else → its `Reason`; a test-defined scheme `zzq-test-scheme://h` and test-defined host `zz_test_host` refused | T08–T11 |
| G3 codec key walk | parsed: `toml::de::DeTable` | file keys ⊆ `{schema_version, profile}` and the 8 profile keys | planted `password`, `extra_args`, sub-tables | the two key lists | `UnknownKey{line,key}`; test-defined key `zz_test_key` | T22 |
| G4 schema hook | `match version { 1 => walk, _ => Unsupported }` | only version 1 decodes | newer or older file overwritten by an old Agent | `1` | `UnsupportedSchemaVersion{line}`; test value 999 | T21 |
| G5 size cap | `metadata` + `take(MAX+1)` before parse | > 1 MiB never parsed | memory/CPU from a huge or endless file | ≤ 1 048 576 bytes, regular file | `TooLarge` / `NotRegularFile` | T29, T53 |
| G6 read-only state | by construction: each write matches on state; `ReadOnly` arm returns first | a file that failed to load is never written | data loss from overwriting a hand-edited file | `Writable` state | `StoreError::ReadOnly` | T47, T48 |
| G7 value-free errors/Debug | by construction: error types hold enums, ids, line numbers and the charset-limited key only; hand `Debug` on text types | no URL, username, auth group or name in logs | personal data in logs | ids, `Field`, `Reason`, line, sanitized key | key outside `[A-Za-z0-9_-]{1,32}` → `None` | T12, T30, T64, T65 |
| G8 temp file | `remove_file` + `create_new` (O_EXCL) | the save never writes through a planted link | symlink at the temp path | a new regular file | `create_new` fails → `Io` | T51 |
| G9 agent dir | `symlink_metadata` | profiles live in a real 0700 directory | a symlinked or wrong-mode dir | real directory | `NotADirectory` | T62 |
| G10 core boundaries (changed) | parsed: `cargo metadata` JSON | core's normal deps ⊆ allow-list | OS crates in core | `serde, serde_json, thiserror, toml, uuid, idna` | any other name fails the test | T67 |

## Test Table

Level: U = unit in module, I = integration (`crates/<c>/tests/`), G = needs a GUI session (WindowServer). Status: all `planned`.

| # | source | test | red → green assertion | level | status |
| --- | --- | --- | --- | --- | --- |
| T01 | AC name, §8 name 64/65 | `profile::text::tests::name_length_boundaries` | `"a"*64`, `"é"*64`, `"a"` Ok; `""` → `Empty`; `"a"*65`, `"é"*65` → `TooLong`; field `name` | U | planned |
| T02 | AC no control chars, §8b text | `text::tests::text_fields_refuse_control_chars` (table field × char) | name/username/auth_group × `\0 \n \r \t \x1b \x7f \u{85} \u{9f}` → `FieldError{field, ControlChar}` | U | planned |
| T03 | AC leading `-`, §8b, KL3 | `text::tests::username_and_auth_group_refuse_leading_dash` | `-x`, `--authgroup=x` → `LeadingDash` for both; `x-y` Ok; name `-x` Ok | U | planned |
| T04 | AC username/auth_group lengths | `text::tests::username_and_auth_group_length_boundaries` | username 1/256 Ok, 0 → `Empty`, 257 → `TooLong`; auth_group 128 Ok, 129 → `TooLong`, `""` → `Empty` (D4), `None` Ok | U | planned |
| T05 | AC protocol, §8b case | `protocol::tests::protocol_closed_list` | 7 values Ok + round-trip `as_str`; `ANYCONNECT`, `openvpn`, `""`, `anyconnect `, test-defined `zz-test-proto` → `NotInList`; `None` → `Anyconnect` | U | planned |
| T06 | AC timeout, §8 9/10/3600/3601 | `options::tests::reconnect_timeout_boundaries` | 10, 3600 Ok; 9, 3601, 0, -1, `i64::MAX` → `OutOfRange` | U | planned |
| T07 | AC fingerprint, §8 43/44/45, §8b | `options::tests::fingerprint_shapes` | valid `pin-sha256:`+43+`=` Ok; 43, 45 chars, `sha1:…`, `sha256:<64 hex>`, `-`/`_` alphabet, no `=`, `*` char, `PIN-SHA256:`, `==` ending, non-canonical 43rd char → `BadFormat` | U | planned |
| T08 | AC URL accepted shapes, §13 line 2, §8 IDN, `[::1]` | `server_url::tests::accepted_shapes_are_stored_as_https` (table) | 12 rows host/IPv4/[IPv6] × bare/https × ±port ±path → exact stored string; `HTTPS://VPN.Example.COM` → `https://vpn.example.com`; `bücher.example` → `https://xn--bcher-kva.example`; `[::1]` → `https://[::1]`; ports 1 and 65535 Ok | U | planned |
| T09 | AC URL refusals, §8b url rows, §8 port 0/65536, `::1` | `server_url::tests::refused_shapes` (table, one row per shape) | `http://h`→Scheme, `file:///etc/passwd`→Scheme, `javascript:alert(1)`→BadPort, `user:pw@h`→UserInfo, `h?x=1`→Query, `h#f`→Fragment, `h\n--script=/tmp/x`→ControlChar, `" h"`,`"h "`→Whitespace, `-h`→LeadingDash, `https://:443`→EmptyHost, `https://[::1`→UnclosedBracket, `h\0`→ControlChar, `h:0`,`h:65536`,`h:`,`h:+1`,`h:123456`→BadPort, `::1`→BadHost, `https://`,`""`→EmptyHost, `h.`,`1.2.3`,`a.-b`,`zz_test_host`,`[fe80::1%en0]`→BadHost, `h/a%zz`,`h/a;b`,`h/é`→BadPath, `h\\x`→BadHost, `zzq-test-scheme://h`→Scheme; all field `server_url` | U | planned |
| T10 | §8 URL 2048/2049 | `server_url::tests::length_boundary` | `https://h.example/`+pad = 2048 bytes Ok; 2049 → `TooLong`; bare input whose https form is 2049 → `TooLong` | U | planned |
| T11 | proptest (app.md test rule) | `server_url::tests::stored_form_reparses_to_itself` | for generated valid URLs: `parse(stored).as_str() == stored` | U | planned |
| T12 | AC no personal data, G7 | `model::tests::debug_redacts_personal_fields` | `format!("{:?}")` of `ProfileInput`, `Profile`, `ProfileName`, `ServerUrl`, `Username`, `AuthGroup` holds none of the markers `MARKERHOST`, `markeruser`, `MarkerGroup`, `MarkerName`; holds the id | U | planned |
| T20 | §8 empty / only schema / missing schema | `codec::tests::empty_and_schema_only_files` | `""`, `"# c\n"`, `"schema_version = 1"`, `+ "profile = []"` → `Ok([])`; `[[profile]]…` without schema → `MissingSchemaVersion` | U | planned |
| T21 | §8 schema 2, G4 | `codec::tests::schema_version_other_than_1_is_refused` | `2`, `0`, `999` → `UnsupportedSchemaVersion{line 1}`; `"1"`, `1.0` → `WrongType{schema_version}` | U | planned |
| T22 | AC unknown keys, §8b TOML, §13 no-secret line | `codec::tests::unknown_keys_are_refused` | top `password = "x"` → `UnknownKey{line, Some("password")}`; profile `password`, `extra_args = ["--x"]`, `[profile.options]`, `zz_test_key` → `UnknownKey` with their lines; key `"me@example.com"` → `key: None` | U | planned |
| T23 | §8b wrong type | `codec::tests::wrong_types_are_refused` | `protocol = 1`, `name = 1`, `reconnect_timeout_secs = "10"` / `1.5`, `server_fingerprint = true`, `profile = "x"`, `[profile]` (table) → `WrongType{line, field}` | U | planned |
| T24 | §8b duplicate key, nesting, bad TOML | `codec::tests::syntax_errors_name_the_line` | duplicate `name` at line 6 → `Syntax{Some(6)}`; unterminated string; 100 nested `[` and 100 nested inline tables → `Syntax` (no stack overflow); `\xff` at line 3 → `NotUtf8{3}` | U | planned |
| T25 | AC missing fields | `codec::tests::missing_required_field_names_it` | each of `id`, `name`, `server_url`, `username` removed → `MissingField{line of the table, field}` | U | planned |
| T26 | AC id malformed / duplicate | `codec::tests::ids_must_be_canonical_v4_and_unique` | `"x"`, v1 uuid, v7 uuid, uppercase v4, braced, simple form → `Invalid{field id, BadFormat}`; same id twice → `DuplicateId{line of 2nd}` | U | planned |
| T27 | AC unique names (file) | `codec::tests::duplicate_names_ignoring_case_are_refused` | `Work` + `work` → `DuplicateName{line, id}` | U | planned |
| T28 | AC/§8 100/101 Profiles (file) | `codec::tests::profile_count_cap` | 100 tables load; 101 → `TooManyProfiles` | U | planned |
| T29 | §8 1 MiB / +1, §8b 2 MiB | `codec::tests::file_size_cap_is_checked_before_parsing` + `tests/profile_store.rs::oversize_file_is_refused_before_parse` | exactly 1 048 576 bytes (valid, comment-padded) loads; +1 byte of invalid TOML → `TooLarge` (not `Syntax`); 2 MiB file through `open` → `TooLarge` | U, I | planned |
| T30 | AC errors carry id + field only, §13 log line | `codec::tests::errors_never_contain_values` (table over each `LoadError` and `StoreError` built from files/inputs holding the markers) | Display and Debug hold `line`, the field key, the id where known; none of the markers | U | planned |
| T31 | AC saved keys ⊆ §2, round trip | `codec::tests::saved_file_holds_only_profile_keys` + proptest `codec::tests::encode_decode_round_trip` | parsed output top keys = `{schema_version, profile}`, profile keys ⊆ the 8; `decode(encode(ps)) == ps` for generated lists (0–5 Profiles, all optional fields both ways) | U | planned |
| T32 | §4c ≤ 1 MiB | `codec::tests::largest_allowed_list_fits_in_the_cap` | 100 Profiles with every field at max length encode to < 1 MiB and decode | U | planned |
| T33 | §8b field shapes via file | `codec::tests::hostile_field_values_in_file_are_refused` (table) | each T02/T03/T05/T07/T09 shape written into a file → `Invalid{line of the value, field}` | U | planned |
| T40 | §13 line 1 | `tests/profile_store.rs::added_profile_reloads_equal_with_private_modes` | `add` → reopen → `list() == [p]`; file mode `0o600`; dir (test-created 0700) `0o700` | I | planned |
| T41 | AC/§13 missing file | `profile_store.rs::missing_file_loads_empty_and_first_save_creates_it` | `open` → `[]`, no file; `add` → file exists 0600 | I | planned |
| T42 | AC/§13 `Work`/`work` | `profile_store.rs::second_name_differing_only_in_case_is_refused` | → `Invalid{name, NotUnique}`; file bytes unchanged | I | planned |
| T43 | §13 duplicate, §8 truncation | `profile_store.rs::duplicate_names_copy_then_copy_n_with_new_v4_id` | `Work copy`, `Work copy 2`, `Work copy 3`; ids differ, version 4; other fields equal; 64×`é` source → name 64 chars ending ` copy`; existing `WORK COPY` → `Work copy 2` | I | planned |
| T44 | AC/§13 update keeps id | `profile_store.rs::update_keeps_id_and_checks_names` | id unchanged; rename `Work`→`WORK` Ok; rename to another Profile's name → `NotUnique`; unknown id → `NotFound` | I | planned |
| T45 | AC delete | `profile_store.rs::delete_removes_exactly_that_profile` | list and reloaded file lack it; unknown id → `NotFound`, bytes unchanged | I | planned |
| T46 | §8 100 Profiles | `profile_store.rs::at_cap_add_and_duplicate_refused_update_delete_work` | 100th add Ok; 101st add and a duplicate → `TooManyProfiles`; update and delete Ok | I | planned |
| T47 | AC read-only, §13 corrupt/schema 2/unknown key, state matrix | `profile_store.rs::failed_load_makes_every_write_read_only` (table: 3 files × 4 writes) | each write → `ReadOnly`; bytes unchanged; no temp file; `load_error()` names line+field; after fixing the file `reload()` Ok and `add` works | I | planned |
| T48 | AC never overwritten/deleted | (in T47) + `profile_store.rs::reload_failure_keeps_file_and_turns_read_only` | a `Writable` store whose file is replaced by a bad one → `reload()` Err, state `ReadOnly`, bytes kept | I | planned |
| T49 | §13 fault-injected save, OS kill-mid-save | `store::tests::interrupted_save_keeps_the_old_file` (table: `AfterTempWrite`, `AfterTempSync`, `Rename`) + `store::tests::dir_sync_failure_keeps_new_list` | → `Io`; file bytes = old; `list()` = old; no temp file / `DirSync` → `Io`, file and `list()` = new | U | planned |
| T50 | §8 leftover temp file | `profile_store.rs::stray_temp_file_is_ignored_then_replaced` | garbage `.profiles.toml.tmp` → `open` Ok with the real list; after `add` the temp file is gone | I | planned |
| T51 | probe P5, G8 | `profile_store.rs::planted_temp_symlink_is_not_followed` | symlink temp → `victim`; `add` Ok; `victim` bytes unchanged | I | planned |
| T52 | §8 dir not writable | `profile_store.rs::unwritable_directory_gives_io_error_and_keeps_old_file` | dir 0500 → `Io(PermissionDenied)`; bytes and `list()` old (skipped with a note when euid is 0) | I | planned |
| T53 | probe P4, G5 | `profile_store.rs::non_regular_files_are_refused_without_blocking` | `profiles.toml` as a directory and as a FIFO (`mkfifo` via `Command`) → `NotRegularFile`, returns | I | planned |
| T54 | AC exact new list after each op | `profile_store.rs::file_matches_memory_after_every_write` | after add/update/delete/duplicate, a fresh `open` lists exactly `store.list()` | I | planned |
| T55 | Outbound order: refusal → zero writes | `profile_store.rs::refused_write_touches_no_file` | invalid add / `NotUnique` / `TooManyProfiles` / `NotFound` → bytes unchanged, no temp file, dir listing unchanged | I | planned |
| T60 | §9b bundle id path | `agent::profiles::tests::profile_path_ends_in_bundle_id` | `profile_dir(base).join(FILE_NAME)` ends with `dev.ofsazib.openconnect-ui/profiles.toml` | U | planned |
| T61 | §13 Agent path lookup | `agent::platform::macos::tests::app_support_from_home` | `/Users/u` → `/Users/u/Library/Application Support`; `None`, `""`, `rel/dir` → `HomeError` | U | planned |
| T62 | §2 dir 0700, D7, G9 | `agent::profiles::tests::ensure_private_dir_cases` | missing → created 0700; existing 0755 → 0700; symlink to a dir and a regular file → `NotADirectory`; missing parent → `NotFound` | U | planned |
| T63 | AC mode 0600 in 0700 dir (Agent level) | `agent::profiles::tests::open_store_creates_private_dir_and_file` | `open_store(tmp)` + `add` → dir 0700, file 0600 | U | planned |
| T64 | §13 log capture | `agent::profiles::tests::load_failure_log_has_line_and_field_only` | tracing captured to a buffer: `profiles_load_failed`, `line`, `server_url`; none of `MARKERHOST`, `markeruser`, `MarkerGroup` | U | planned |
| T65 | §11 QA, §8b "through the full app" | `crates/agent/tests/profiles_startup.rs::agent_start_logs_profile_load_failure_without_values` (table: unknown `password` key, schema 2, bad URL) + `…_logs_profile_count` | `HOME=tmp`, `--self-test-quit` → exit 0; file bytes unchanged; stderr has `profiles_load_failed` + field, no markers / valid file → `profiles_loaded count=2` | I, G | planned |
| T66 | existing test isolation | `tray_quit.rs` sets `HOME` to a temp dir | still exit 0, `tray-ready`; no write under the real home | I, G | planned |
| T67 | §9b deps, G10 | `crates/core/tests/boundaries.rs::core_has_no_os_or_runtime_dependency` | allow-list `serde, serde_json, thiserror, toml, uuid, idna`; red before the list is extended | I | planned |
| — | §9b `ipc` untouched | probe P13 | `git diff --stat origin/dev -- crates/core/src/ipc` empty | probe | planned |
| — | §9b `make security` licences | probe P14 | `make x CMD="cargo deny check licenses bans sources"` exit 0 | probe | planned |
| — | §13 UI thread / OS states beyond kill / IPC | — | — | — | N/A — no UI, no Helper call; start-up load runs before the event loop (D8) |
| — | Checklist: Roles, Deny by default | — | — | — | N/A — library API in a single-user process; no entry point with a permission |
| — | Checklist: Concurrency | — | — | — | N/A — every write takes `&mut self`, so in-process callers are serialised by the compiler; multi-process is out of scope (KL1) |
| — | Checklist: External failure | T49, T52 | — | — | covered there |
| — | Invariant: secrets | T22 (`password =` refused), T31 (saved keys ⊆ §2) | — | — | covered there |

## Threat & Probe Matrix

Run first at build; each row maps to a test above.

| # | Probe | Expected | Test |
| --- | --- | --- | --- |
| P1 | Every §8b URL shape + test-defined scheme/host | refused, field `server_url` | T09 |
| P2 | URL look-alikes: `https://h:443@evil`, `https://h%2f..`, fullwidth `ｈ.example`, `xn--` invalid label, `HTTPS://`, port `0443` | `UserInfo`; `BadHost`; accepted as `https://h.example`; `BadHost`; lowercase; stored `443` | T08/T09 rows |
| P3 | TOML tricks: dotted key `profile.x = 1`, inline `profile = [{…}]`, quoted key `"name"`, hex `schema_version = 0x1`, `reconnect_timeout_secs = 99999999999999999999` | `WrongType{profile}`; inline accepted; same key as `name`; accepted as 1; `Invalid{reconnect_timeout_secs, OutOfRange}` | T20–T24 rows |
| P4 | `profiles.toml` is a FIFO / a dir / a symlink to `/dev/zero` | `NotRegularFile`; `NotRegularFile`; char device → `NotRegularFile` | T53 |
| P5 | Symlink planted at the temp path | target untouched | T51 |
| P6 | Every write in `ReadOnly` × each load-failure kind | `ReadOnly`, bytes unchanged | T47 |
| P7 | Fault at each save stage | old file or new file, never partial; memory matches file | T49 |
| P8 | Personal data in Display/Debug/log of each error and type | no markers | T12, T30, T64, T65 |
| P9 | Duplicate at cap; duplicate name truncation on multibyte chars | `TooManyProfiles`; valid 64-char name | T43, T46 |
| P10 | Rename to own name in another case | Ok | T44 |
| P11 | Deep nesting near toml's limit (80) and beyond, inside the 1 MiB cap | `Syntax`, no overflow | T24 |
| P12 | Unknown key with a non-printable / e-mail-like name | `key: None` in the error | T22 |
| P13 | `ipc` module untouched | empty diff | probe |
| P14 | New crates licences / bans | `cargo deny` exit 0 | probe |

### State matrix (security_sensitive)

| Store state | add | update | delete | duplicate | list/get | reload |
| --- | --- | --- | --- | --- | --- | --- |
| `Writable`, < 100 | Ok / field error / `NotUnique` | Ok / `NotFound` / `NotUnique` | Ok / `NotFound` | Ok / `NotFound` | the list | Ok → `Writable`; Err → `ReadOnly` (T48) |
| `Writable`, = 100 | `TooManyProfiles` | Ok | Ok | `TooManyProfiles` | the list | as above |
| `ReadOnly` (each `LoadError` kind) | `ReadOnly` | `ReadOnly` | `ReadOnly` | `ReadOnly` | empty / `None` | Ok → `Writable` (T47) |

Roles and proof types: N/A — one local user, no authentication in this layer.

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| Other writers of `profiles.toml` (`grep -rn "profiles.toml" crates/` → none before this task) | — | yes, `ProfileStore` is the only writer | — |
| External editor while the Agent runs | overwrites/is overwritten | no | KL1 |
| A second Agent process | two writers | no | KL1 (single instance is app.md's rule) |
| Keychain items per Profile on delete (004/008) | delete should drop secrets | not in this task | 004 owns it (§3) |
| `ocui_core::ipc` | none (no new message) | yes | P13 |

## Outbound order

N/A for network or jobs — this task makes no outbound call. The one external write is the file
save: the new list is built from parsed types (refusals return before `write_atomic`), so a refusal
writes nothing — T55.

## Known limits

1. One Agent process, no file lock; an external edit while the Agent runs is overwritten on its next save (task §8).
2. Shape-only validation; the server is not contacted (task §8).
3. A real username or auth group starting with `-` is refused (task §8).
4. Text fields refuse Unicode control characters (`char::is_control`, category Cc) only; format characters (Cf: bidi overrides, zero-width joiners) in `name`, `username`, `auth_group` are accepted.
5. Name uniqueness compares `str::to_lowercase`, not full Unicode case folding (`STRASSE` and `straße` are distinct).
6. Server URL paths accept only `A-Z a-z 0-9 - . _ ~ /` and `%XX`; other RFC 3986 path characters (`;`, `=`, `,`, `@`, `:`, `!`, `$`, `&`, `'`, `(`, `)`, `*`, `+`) are refused. A trailing-dot host and a host whose last label is all digits (not a valid IPv4) are refused; single-label hosts (`vpn`) are accepted.
7. The regular-file check and the open of `profiles.toml` are two calls (a swap between them by the same user is not detected; the bounded read still caps it at 1 MiB + 1).
8. A directory fsync failure after the rename returns `Io` while the new list is already in the file and in memory.
9. T52 (unwritable directory) cannot run as root; it is skipped when the effective uid is 0.

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| DF1 `docs/03-backlog/tasks/p01-mvp/001-profile-model-and-profiles-toml-store.md` §6 AC 1 | `is refused (serde \`deny_unknown_fields\`) (FR-PROF-002).` | `is refused: the codec walks the parsed TOML table (\`toml::de::DeTable\`) against a closed key list, and any other key fails with \`UnknownKey\` (FR-PROF-002).` |
| DF2 same file §8 _Known limits_ (after item 3) | — | items 4–9 of _Known limits_ above, verbatim |
| DF3 `docs/01-technical-specs/07-coding-standards/app.md:80-81` | `(\`~/Library/Application Support/<bundle id>/\`\n  via the \`directories\` crate)` | `(\`~/Library/Application Support/<bundle id>/\`,\n  from \`$HOME\` in the Agent's \`platform/\` module)` |
| DF4 `docs/01-technical-specs/01-architecture/architecture.md:18` | `  domain/       Profile, Connection state, Reconnect policy, Server fingerprint` | `  profile/      Profile model, field types (incl. Server fingerprint), profiles.toml codec and store\n  domain/       Connection state, Reconnect policy` |
| DF5 `crates/core/src/lib.rs:3-4` | `Holds what the Agent and the Helper share: the bundle id and the Agent ⇄ Helper IPC protocol\n//! ([\`ipc\`]).` | `Holds the bundle id, the Agent ⇄ Helper IPC protocol ([\`ipc\`]) and the Profile model with its\n//! \`profiles.toml\` store ([\`profile\`]).` |
| DF6 `crates/core/Cargo.toml:3` | `IPC protocol types and session state machines` | `IPC protocol types, session state machines and the Profile model and store` |
| DF7 `crates/core/tests/boundaries.rs` allow-list | `["serde", "serde_json", "thiserror"]` | `["serde", "serde_json", "thiserror", "toml", "uuid", "idna"]` |
| DF8 `crates/agent/src/platform/mod.rs:1` | `The Agent's OS calls. Only this module touches the OS directly.` | unchanged text; adds `pub use macos::app_support_dir;` (no sentence becomes false) |

Searches: `grep -rn -e "profiles.toml" -e "directories" -e "Application Support" -e "deny_unknown_fields"` over `docs/`, `crates/`, `README.md`, `AGENTS.md`; hits outside the rows above are spec/register sentences this task makes true (requirements.md:129–130, spec v1:53, threat-model.md:23,29,39) or 000.01 logs.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G10 each have threat line, allow-list, default-branch refusal with the exact error variant, and a test-defined unknown construct (`zz-test-proto`, `zzq-test-scheme`, `zz_test_host`, `zz_test_key`, version 999). Every §8b line maps to T02/T03/T05/T07/T09/T22–T24/T29. |
| 2 Kinds | pass | Closed lists: `Field` (10), `Reason` (18), `LoadError` (14), `StoreError` (5), `Protocol` (7), `SaveStage` (4), URL host kinds (DNS/IPv4/[IPv6]; else `BadHost`). Searched §6/§8/§8b for every named kind: IDN, port 0/65536, `[::1]`, `::1`, NUL, C1, URL-safe base64 — each has a row. |
| 3 Locks | N/A — no lock | writes take `&mut self`, serialised in-process by the compiler; multi-process is KL1 |
| 4 Tests | pass | every AC (13), §8 bullet (10), §8b shape group (5), §9b (3) and §13 line (13) has a row above; N/A rows carry reasons |
| 5 Known limits | pass | KL1–KL9; DF2 copies 4–9 into §8 |
| 6 Siblings | pass | `grep -rn "profiles.toml\|Application Support" crates/` → no hit before this task; Keychain on delete is 004 (§3) |
| 7 Doc fixes | pass | searches listed under _Doc fixes_; DF1–DF8 |
| 8 Outbound order | N/A — no outbound call | the file save is the only external write; refusal-before-write is T55 |
| 9 Stale text | pass | D1–D8 are decisions, not open questions; no other task's round numbers; Rust test idioms only |

## Step-by-Step Instructions

1. `Cargo.toml`: add `uuid = { version = "1.29.3", default-features = false, features = ["std", "v4"] }`, `idna = "1.1.0"` to `[workspace.dependencies]`. `crates/core/Cargo.toml`: `toml`, `uuid`, `idna` under `[dependencies]`, `tempfile` under `[dev-dependencies]`; description (DF6). `cargo update -p uuid -p idna` only as needed for the lock.
2. `crates/core/tests/boundaries.rs`: extend the allow-list (DF7) — T67 red first (add deps → fails), then green.
3. `crates/core/src/profile/{mod,field,text,protocol,options,server_url,model}.rs`: tests T01–T12 first (red), then the types.
4. `crates/core/src/profile/codec.rs`: T20–T33 first, then `decode`/`encode`/`migrate`.
5. `crates/core/src/profile/store.rs`: unit T49 first, then `crates/core/tests/profile_store.rs` T29 (I), T40–T55; then `ProfileStore`.
6. `crates/core/src/lib.rs`: `pub mod profile;`, docstring (DF5).
7. `crates/agent/Cargo.toml`: no new crate (`tempfile` dev-dep exists). `crates/agent/src/platform/macos.rs` + `mod.rs`: `app_support_dir`, `app_support_from_home`, T61. `crates/agent/src/profiles.rs` + `pub mod profiles;` in `lib.rs`: T60, T62–T64 first.
8. `crates/agent/src/main.rs`: open + log on the menu-bar path (D8). `crates/agent/tests/tray_quit.rs`: `HOME` → temp dir (T66); new `crates/agent/tests/profiles_startup.rs` (T65).
9. Docs: DF3, DF4 (DF1, DF2 are task-doc rows for the orchestrator).
10. Runs (quick): `make tools-up`; `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings && cargo nextest run --workspace --all-features --locked -E 'package(ocui-core) | test(/profiles/) | binary(tray_quit) | binary(profiles_startup)'"`; probes P13, P14; `node scripts/claims-scan.mjs`.
