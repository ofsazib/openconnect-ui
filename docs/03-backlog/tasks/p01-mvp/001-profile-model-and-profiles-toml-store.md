---
task: 001
title: [Desktop] Profile model and profiles.toml store
type: Story
priority: P1
status: Changes Requested
epic: MVP: menu bar, Profiles, Keychain, connect and auto-reconnect
parent:
depends_on: [000.01]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §Vocabulary (Profile), §F2, §Users and scope; tech §4 Data, §6 Invariants; architecture.md _Data_
adr_refs: [0001]
fr_refs: [FR-PROF-002, FR-PROF-001]
security_sensitive: true # input filter: Profile fields (server URL, options) are validated at the boundary and later reach the Helper
data_loss: false
estimate: 3
created: 2026-11-25
---

# 001 — [Desktop] Profile model and profiles.toml store

## 1. Objective

Give the app its Profile: a typed, validated model of one VPN endpoint and a store that keeps
Profiles in `~/Library/Application Support/dev.ofsazib.openconnect-ui/profiles.toml`, written
atomically, versioned, with no secrets in it. Every later P1 task (Keychain, connect, menu,
Settings window) builds on this model.

## 2. Scope

- `ocui-core::profile`: the `Profile` type and its validation, a versioned TOML codec
  (`schema_version = 1`), and a `ProfileStore` over a directory passed in by the caller.
- Profile fields (closed list): `id` (UUID v4, immutable), `name`, `server_url`, `protocol`,
  `username`, `auth_group` (optional), `options` = `reconnect_timeout_secs` (optional),
  `server_fingerprint` (optional). All are keys of the `[[profile]]` table (no `options`
  sub-table).
- Store operations: load, list, get by id, add, update (by id), delete (by id), duplicate (new
  id, name "<name> copy", "<name> copy 2"…), each followed by an atomic save.
- Agent platform module: resolves `~/Library/Application Support/dev.ofsazib.openconnect-ui/`
  (bundle id from `ocui-core`), creates it with mode 0700 if missing, sets an existing one to
  0700, refuses a symlink or non-directory there, and opens the store.

## 3. Out of Scope

- Any UI for Profiles (Settings window: 011); the menu (009).
- Passwords, Session cookies, Keychain (004, 008): no secret field exists in the model.
- Building openconnect arguments from a Profile (005); setting the Server fingerprint on first
  connect (013) — this task only stores and validates the field.
- Migrations from older schema versions: version 1 is the first; the codec has the hook.
- Watching the file for external edits; multi-process locking (one Agent instance).

## 4c. Technical Requirements — Desktop

- Design reference: none; no window or menu.
- Menus / windows: [N/A — model and store only]
- Platform code: only the Application Support path lookup, behind the Agent's platform module
  (`$HOME/Library/Application Support`); `ocui-core` gets a `&Path`.
- Threads: store calls are synchronous and small (≤ 1 MiB); callers (009/011) run them off the
  UI thread. No async in core.
- Stored data: `profiles.toml`, mode 0600, directory 0700. Top-level `schema_version = 1` and
  `[[profile]]` tables. Written as temp file in the same directory → fsync → rename → fsync
  directory. No secrets, ever (there is no field that can hold one).
- Processes and IPC: [N/A — no Helper call in this task]
- OS states: killed mid-save leaves either the old or the new file, never a partial one (rename
  is atomic); a stray temp file from a crash is ignored on load and replaced on the next save.
- Accessibility: [N/A — no UI]

## 5. Functional Requirements

- FR-PROF-002 — full: Profiles are stored as TOML in
  `~/Library/Application Support/dev.ofsazib.openconnect-ui/profiles.toml` with no secrets in it.
- FR-PROF-001 — model part: add, edit, delete and duplicate Profiles (name, server URL,
  protocol, username, auth group, options) through the store API; the UI part is 011.

## 6. Acceptance Criteria

- A Profile has exactly the fields in §2; `profiles.toml` with any other key, at the top level
  or in a `[[profile]]` table, is refused: the codec walks the parsed TOML table
  (`toml::de::DeTable`) against a closed key list, and any other key fails with `UnknownKey`
  (FR-PROF-002).
- `name`: 1–64 chars, no control characters, unique among Profiles ignoring case; otherwise
  add/update is refused with a typed error naming the field (FR-PROF-001).
- `server_url` accepts a DNS hostname, an IPv4 address or a bracketed IPv6 address, each with an
  optional port (1–65535) and path, written bare or with `https://`, and is stored as
  `https://…`. It refuses `http://` and every other scheme, userinfo, query, fragment,
  whitespace or control characters, an empty host, a leading `-`, and more than 2048 bytes. The
  check is a parse into a typed `ServerUrl` (by construction: the only way to get one is the
  parser) (FR-PROF-001).
- `protocol` is one of the closed list `anyconnect` (default), `gp`, `pulse`, `nc`, `f5`,
  `fortinet`, `array`; any other value is refused (FR-PROF-001).
- `username` 1–256 chars; `auth_group` absent or 1–128 chars (an empty string is refused; "no
  auth group" is the absent key); no control characters and no
  leading `-` in either (FR-PROF-001).
- `reconnect_timeout_secs` absent or 10–3600; `server_fingerprint` absent or openconnect's
  public-key pin `pin-sha256:` followed by exactly 44 standard base64 characters ending in `=`
  that are the canonical encoding of 32 bytes (the 43rd character's 6-bit value is a multiple
  of 4) (the SHA-256 of the server's public key, as openconnect prints it) (FR-PROF-001).
- `id` is a UUID v4 assigned on add and duplicate, and is never changed by update; a file with
  a duplicate or malformed id is refused (FR-PROF-001).
- At most 100 Profiles; a file larger than 1 MiB is refused before parsing (FR-PROF-002).
- Every successful add/update/delete/duplicate leaves `profiles.toml` holding exactly the new
  list, written by temp file + fsync + rename, mode 0600 in a 0700 directory (FR-PROF-002).
- A missing file loads as zero Profiles and is created on the first save (FR-PROF-002).
- A file that can't be read (bad TOML, unknown `schema_version`, a validation failure) is never
  overwritten or deleted: load returns a typed error with no field values: the line and field
  for a key or value error (`UnknownKey` names the key only when it is 1–32 chars of
  `[A-Za-z0-9_-]`), the line for a TOML syntax error, and the kind alone for a file over 1 MiB,
  not a regular file, not readable, a missing `schema_version` or more than 100 Profiles; and
  the store is read-only until a reload succeeds; every write returns `ReadOnly` (FR-PROF-002).
- While read-only, `list()` is empty and `get()` returns none (FR-PROF-002).
- The saved TOML contains only the fields in §2; a round trip (save → load) gives equal Profiles
  (FR-PROF-002).
- Errors and logs carry the Profile id and the field name, never the server URL, username or
  auth group (no personal data in logs).

## 8. Edge Cases

- Empty file, a file with only `schema_version = 1`, a missing `schema_version` → zero Profiles,
  zero Profiles, refused.
- `schema_version = 2` (newer) → refused, read-only, file untouched.
- Two Profiles named `Work` and `work` → the second add is refused.
- Duplicate of a Profile whose "<name> copy" exists → "<name> copy 2"; a duplicate whose new
  name would exceed 64 chars is truncated before the suffix.
- 100 Profiles present → add and duplicate refused; update and delete still work.
- Server URL boundaries: exactly 2048 bytes OK, 2049 refused; port 0 and 65536 refused;
  `[::1]` OK, `::1` without brackets refused; IDN host stored in punycode.
- File exactly 1 MiB loads; 1 MiB + 1 byte refused.
- A leftover temp file in the directory is ignored by load.
- Directory not writable → save returns an I/O error; the old file is intact.
- Known limits:
  1. The store assumes one Agent process (no file lock); an external edit while the Agent runs
     is overwritten on its next save.
  2. Validation is of shape only: the server is not contacted, so a valid URL can still point
     at the wrong host.
  3. A real username or auth group starting with `-` is refused (it would look like an
     openconnect flag).
  4. Text fields refuse Unicode control characters (`char::is_control`, category Cc) only;
     format characters (Cf: bidi overrides, zero-width joiners) in `name`, `username`,
     `auth_group` are accepted.
  5. Name uniqueness compares `str::to_lowercase`, not full Unicode case folding (`STRASSE` and
     `straße` are distinct).
  6. Server URL paths accept only `A-Z a-z 0-9 - . _ ~ /` and `%XX`; other RFC 3986 path
     characters (`;`, `=`, `,`, `@`, `:`, `!`, `$`, `&`, `'`, `(`, `)`, `*`, `+`) are refused. A
     trailing-dot host and a host whose last label is all digits (not a valid IPv4) are refused;
     single-label hosts (`vpn`) are accepted.
  7. The regular-file check and the open of `profiles.toml` are two calls (a swap between them by
     the same user is not detected; the bounded read still caps it at 1 MiB + 1).
  8. A directory fsync failure after the rename returns `Io` while the new list is already in the
     file and in memory.
  9. T52 (unwritable directory) cannot run as root; it is skipped when the effective uid is 0.
  10. An unknown key of 1–32 `[A-Za-z0-9_-]` characters is named in the load error and log, so a
      key that is itself a user name or token would be logged (review r1 N2 / sec N4).
  11. `username` and `auth_group` accept a space before `-`, a Unicode minus and format or
      line-separator characters; they are safe only as one argv element (`--user=<v>`), which
      task 005 must keep and test (sec N2).
  12. Server URL paths keep `%00` / `%0a` percent-encoded; 005 passes the URL as one argument
      (review r1 N3 / sec N3).
  13. A directory planted at the temp path `.profiles.toml.tmp` makes every save fail with `Io`
      until it is removed; the old file is kept (review r1 N5). The 0700 check and the chmod of
      the Application Support directory are two steps (a same-user swap between them is
      outside the threat model) (sec N6).

## 8b. Hostile shapes

- Guard: Profile field validation at the file and API boundary. Threat model: protects later
  stages (argument builder 005, Helper 006) from malformed or injected values that came in
  through a hand-edited or planted `profiles.toml`; it does not protect against a malicious
  user on their own Mac, who can edit the file anyway. Closed allow-list: the fields and value
  rules in §6; the default branch refuses everything else.
- Refused shapes, each a §13 test:
  - `server_url`: `http://h`, `file:///etc/passwd`, `javascript:…`, `user:pw@h`, `h?x=1`,
    `h#f`, `h\n--script=/tmp/x`, ` h`, `h `, `-h` (looks like a flag), empty host
    `https://:443`, `https://[::1` (unclosed), a NUL byte.
  - `name`, `username`, `auth_group`: a NUL byte, `\n`, `\r`, a tab, other C0/C1 controls;
    `username` / `auth_group` starting with `-` (e.g. `--authgroup=x`).
  - TOML: an unknown key (`password = "x"`, `extra_args = [...]`), a wrong type
    (`protocol = 1`), a duplicate key, a 2 MiB file, deeply nested tables.
  - `protocol = "ANYCONNECT"` (case) and `"openvpn"` → refused.
  - `server_fingerprint = "sha1:…"`, `"sha256:<hex>"`, 43 or 45 base64 chars, URL-safe base64
    (`-`, `_`), missing padding, non-base64 characters → refused.

## 9. Dependencies

- 000.01 (workspace, `ocui-core`, bundle id in `[workspace.metadata.app]`).

## 9b. Interactions with merged work

- `ocui-core`'s `build.rs` exposes the bundle id; the Agent's path lookup uses it (checked by a
  test that the resolved path ends in `dev.ofsazib.openconnect-ui/profiles.toml`).
- Workspace lints (`unsafe_code` forbidden, clippy `-D warnings`) and `deny.toml`: new crates
  (`uuid`, `idna` with its ICU crates; `toml` already present) must pass `make security`
  (licences on the `deny.toml` allow-list: MIT/Apache, Unicode-3.0).
- `ocui-core::ipc` is untouched: no new IPC message in this task.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
  `ServerUrl`, `ProfileName`, `Username`, `AuthGroup`, `Fingerprint` newtypes with
  `TryFrom<&str>`; `#[serde(try_from = "String")]` so the codec can't produce an unvalidated
  value.
- `toml` is already a workspace dependency (build-dep of core); add it as a normal dependency.
- `uuid` with `v4` and `serde` features.

## 11. QA Notes

- No UI yet: QA verifies through the tests and by inspecting the file after a scripted add
  (a test binary or `make x CMD=…`), then again after 011 ships.
- Hand-edit `profiles.toml` with an unknown key, then start the Agent: the file is untouched and
  the error is logged with the field name only.

## 12. Story Points / Estimate

- 3

## 13. Testing Requirements

### Desktop

- [ ] Given a valid Profile, when added and the store is reloaded, then the loaded Profile
      equals it and the file is mode 0600 in a 0700 directory.
- [ ] Given each accepted server URL shape (hostname, IPv4, `[IPv6]`, each bare and `https://`,
      with and without port and path), then it is stored as `https://…` (table test).
- [ ] Given each refused shape in §8b, then add/update/load refuses it with the typed error
      naming the field (table test, one row per shape).
- [ ] Given each boundary in §8 (name 64/65, URL 2048/2049, port 0/1/65535/65536, timeout
      9/10/3600/3601, fingerprint 43/44/45 chars, 100/101 Profiles, file 1 MiB/+1 byte), then accept/refuse as stated.
- [ ] Given `Work` exists, when `work` is added, then refused; duplicate produces "copy",
      "copy 2", and a new UUID.
- [ ] Given an update, then the id is unchanged.
- [ ] Given a corrupt file / `schema_version = 2` / an unknown key, when loaded, then the error
      names the line (and the field or key where there is one) without values, every write
      returns `ReadOnly`, and the file's bytes
      are unchanged.
- [ ] Given a save interrupted after the temp write (fault-injected), then the old file is
      intact; a leftover temp file is ignored on the next load.
- [ ] Given a missing file, then load gives zero Profiles and the first save creates it.
- [ ] Given a Profile with a server URL and username, when an error is logged or displayed,
      then neither value appears (log-capture test).
- [ ] Core logic is tested in `ocui-core` with a temp dir (no macOS API); the Agent path lookup
      has its own test.
- [ ] UI thread, OS states beyond kill-mid-save, IPC: N/A — no UI or Helper call in this task.
- [ ] No secret in the file: there is no secret field; the unknown-key test with `password =`
      proves the file can't carry one.

## 14. Spec Reference Summaries (Pre-fetched)

- §Vocabulary: a Profile is one saved VPN endpoint: name, server URL, protocol, username, auth
  group, options.
- §F2: add, edit, delete, duplicate; stored as TOML in
  `~/Library/Application Support/<app>/profiles.toml`, no secrets in it.
- §Users and scope / NFR-PLAT-002: wraps openconnect; protocols `anyconnect`, `gp`, `pulse`,
  `nc`, `f5`, `fortinet`, `array` (AnyConnect/ocserv primary).
- architecture.md _Data_: `profiles.toml` owned by the Agent; versioned serde with a migration
  per old version; written atomically; no secrets. Keychain items use service = bundle id.
- tech §6 / AGENTS.md: validate at the boundary (typed, size-limited, unknown fields
  refused); no personal data in logs; secrets only in the Keychain.
- ADR 0001: `core` is OS-neutral (profile model lives there); `agent` owns user files.
