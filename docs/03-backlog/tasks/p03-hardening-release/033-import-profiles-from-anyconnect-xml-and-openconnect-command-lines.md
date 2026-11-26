---
task: 033
title: [Desktop] Import Profiles from AnyConnect XML and openconnect command lines
type: Story
priority: P3
status: Changes Requested
epic: Kill switch, import, signed and notarized releases
parent:
depends_on: [011]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §F17, §F2; tech §6 (validate at the boundary); app.md _External input_
adr_refs: []
fr_refs: [FR-IMP-001]
security_sensitive: true # input filter: parses untrusted files and pasted text into Profiles
data_loss: false
estimate: 5
created: 2026-11-25
---

# 033 — [Desktop] Import Profiles from AnyConnect XML and openconnect command lines

## 1. Objective

Let users bring their existing VPN setups across: read Cisco AnyConnect profile files and pasted
`openconnect` command lines, show what would be imported (and what can't be), and add only what
the user picks — never passwords, never options the app doesn't support.

## 2. Scope

- `ocui-core::import`: two parsers that produce candidate Profiles (validated through 001's
  types) plus a list of skipped items with a reason:
  - **AnyConnect XML** (`AnyConnectProfile`): each `ServerList/HostEntry` → name `HostName`,
    server `HostAddress` with `UserGroup` (if any) as its URL path (openconnect's `--usergroup`; a `HostAddress` that already has a path keeps it and `UserGroup` is listed as not imported), protocol `anyconnect`; everything
    else → skipped with its element name. Limits: file ≤ 1 MiB, ≤ 100 host entries; DTDs,
    entities and external references refused (no XXE); namespaces ignored.
  - **openconnect command line**: split by the import's own sh-style lexer (no expansion, no execution);
    the line must start with `openconnect` (or a path ending in `/openconnect`), optionally after one `sudo`; both are dropped; a line starting with anything else, or holding a character outside the lexer's closed list (§8 Known limit 3: pipes, `&`, redirections, command separators, parentheses, a line break that is neither a `\` continuation nor trailing), is refused as a whole; mapped flags (closed list): `--protocol`,
    `-u/--user`, `--authgroup` (→ auth group), `-g/--usergroup` (→ the server's URL path, as openconnect does; a server that already has a path keeps it and `--usergroup` is listed as not imported), `--servercert` (a `pin-sha256:` value), `--reconnect-timeout`,
    the one server (positional or `--server`); every other flag → skipped with its name (values of
    `--passwd*`, `--cookie*`, `--token-secret`, `--script*` are never read or shown);
    ≤ 4 KiB input.
  - A candidate without a username (every AnyConnect entry; a command line without `-u`) is checked field by field with 001's types except `username`; the sheet's `Username for Profiles without one` field fills it, `Import` is enabled only when every checked candidate has a valid username, and `Import` runs 001's full validation through `ProfileStore::add_many` (one save, all or nothing).
- Settings: `Import…` → a sheet with `Choose AnyConnect file…`, `Find AnyConnect profiles` (reads
  `*.xml` in `/opt/cisco/secureclient/vpn/profile` and `/opt/cisco/anyconnect/profile`, if
  readable), and a paste box with `Read`; a preview list (checkbox, name, server, protocol, any
  username/auth group) and a `Not imported` list (item + reason); name clashes renamed
  `<name> (imported)`, `… (imported 2)`; `Import` adds the checked ones through 001's store
  (one save), `Cancel` adds nothing.

## 3. Out of Scope

- Importing passwords, certificates, TOTP secrets or scripts; exporting Profiles.
- Other clients' formats (GlobalProtect, Pulse configs).

## 4c. Technical Requirements — Desktop

- Design reference: 011's Settings window.
- Menus / windows: the import sheet, preview and `Not imported` lists, buttons as above.
- Platform code: `NSOpenPanel` for the file picker (filtered to `.xml`); file reads on a worker.
- Threads: parsing on a worker; results to the UI by message.
- Stored data: imported Profiles in `profiles.toml` through 001's store; nothing else.
- Processes and IPC: none (nothing is executed; the pasted command is only parsed).
- OS states: the Cisco folders missing or unreadable → `No AnyConnect profiles found`.
- Accessibility: lists with headers; checkboxes labelled by Profile name.

## 5. Functional Requirements

- FR-IMP-001 — full: import Profiles from AnyConnect XML and from openconnect command lines.

## 6. Acceptance Criteria

- A sample AnyConnect XML with 3 host entries (fixture) yields 3 candidates with the mapped
  fields; unmapped elements appear in `Not imported` (FR-IMP-001).
- Each supported command-line form (long/short flags, `--flag=value` and `--flag value`, quoted
  values, leading `sudo`) yields the expected candidate; unsupported flags appear in
  `Not imported` by name only (FR-IMP-001).
- No value of `--passwd*`, `--cookie*`, `--token-secret` or `--script*` is stored, shown or logged
  (FR-IMP-001).
- Every candidate passes through 001's validation; a failing one is listed in `Not imported` with
  the field (e.g. `server_url: scheme is not https`) (FR-IMP-001).
- Nothing is written until `Import`; `Import` writes exactly the checked candidates in one save;
  name clashes are renamed as stated (FR-IMP-001).
- XML with a DTD, an entity, an external reference, over 1 MiB, or over 100 entries is refused as a
  whole with a clear message (FR-IMP-001).

## 8. Edge Cases

- A command line with two servers → refused (`more than one server`).
- `HostAddress` with a path or port → kept (001 accepts both).
- An XML profile with only `HostName` entries that aren't addresses → each validated by 001.
- 100 existing Profiles (001's cap) → the import offers only as many as fit, with a note.
- Known limits:
  1. Only the listed flags and XML elements are imported; anything else is listed as not
     imported.
  2. Imported Profiles have no stored password or pin; the first connect asks (012, 013).
  3. One command per paste. The line must start with `openconnect` (or a path ending in
     `/openconnect`), optionally after one `sudo`; anything else before it (environment
     assignments, `sudo`'s own options) refuses the line. The text is split by the import's own
     sh-style lexer, which passes only (closed list): unquoted ASCII letters and digits, the
     characters `! # $ % * + , - . / : = ? @ [ ] ^ _ { } ~` and the backtick (`#` inside a
     word; a `#` that starts a word begins a comment to the end of its line) and non-ASCII
     characters; spaces and tabs between words; `'…'` and `"…"` quoted text and `\`-escaped
     characters that hold no `|`, `;`, `<`, `>` or line break; a `\` line continuation; line
     breaks, spaces and tabs after the last word. Anything else refuses the whole line
     (`shell syntax`), in the `openconnect` token and `sudo` as in every argument: an unquoted
     `|`, `&`, `;`, `<`, `>`, `(` or `)` (pipes, background and command separators,
     redirections, here-strings, subshells), a line break that is neither a `\` continuation
     nor trailing, and a quoted or escaped `|`, `;`, `<`, `>` or line break. So a username or
     auth group can't hold `|`, `;`, `<`, `>` or a line break. `$`, backticks and glob
     characters are kept as literal text (nothing is expanded or run).
  4. Abbreviated long options (`--prot=gp`) are not recognised; an option not in openconnect
     9.21's `--help` list is listed by name and assumed to take a value, so
     `--unknown vpn.example.com` is refused `no server`.
  5. XML: UTF-8 only; a DTD, a processing instruction, or an entity other than
     `lt gt amp apos quot` and character references refuses the whole file; element depth ≤ 32.
  6. The paste box and the read job's text are zeroized; the split tokens, the read's working copy of the text and egui's input events are not.
  7. The file picker blocks the menu-bar event loop while it is open.
  8. `Find AnyConnect profiles` reads at most 32 `.xml` regular files per folder (no symlinks,
     no subfolders); at most 100 candidates per read; `Not imported` shows at most 200 rows, then one `… and N more` row, where N counts each row after the first 200 distinct ones (a row repeated after the 200th is counted again);
     shown names are cut to 64 characters.
  9. `--servercert` values other than `pin-sha256:` are not imported.
  10. A command-line candidate is named after its server's `host[:port]` (cut to 64 chars); an
      entry identical to an earlier one is listed as not imported (`same as an earlier entry`).
  11. The preview and `Not imported` show names and servers from the input, in the window only,
      never in logs.
  12. A mapped option given more than once: the last one is imported (as openconnect does) and
      the earlier ones are listed by name (`given again later`); `-g` and `--usergroup` count as
      one option.
  13. A user group (`-g`/`--usergroup`/`UserGroup`) is checked only by 001's URL path rules, so
      `..` segments pass.
  14. An unquoted `&` refuses the line (a shell background separator), so `-u alice&S` stores nothing; an auth group or username with `&` is pasted quoted (`'R&D'`, `"R&D"` or `R\&D`) (fix round 2; replaces the r1 N1 accepted risk).
  15. `Find AnyConnect profiles` checks each file with `symlink_metadata` and then opens it; a
      file swapped for a FIFO in between could stall the Settings worker. This needs write access
      to the root-owned Cisco folders (accepted risk, review 033 r1-sec N2).

## 8b. Hostile shapes

- Guard: the two parsers. Threat model: a hostile XML file or pasted text causing resource
  exhaustion, external fetches, code execution, or values that bypass 001's rules. Allow-list:
  the mapped elements and flags; everything goes through 001's types. Refused, each a §13 test:
  billion-laughs XML, an external entity to `file:///etc/passwd`, a DTD fetch URL, a 2 MiB file,
  101 entries, deeply nested elements, a command line with an unquoted `$(id)` or `;` (refused `shell syntax`), with backticks or a quoted `'$(id)'` (kept as literal text, then refused by 001 if it lands in a field), with a line break before a value (refused `shell syntax`), `--script=/tmp/x` (skipped by name),
  a 5 KiB paste, NUL bytes, a server `-x`.

## 9. Dependencies

- 011 (Settings window; through it 001's store and 009's menu refresh).

## 9b. Interactions with merged work

- 001's store and validation are the only way in (one save per import); the menu refreshes as for
  any Settings change.
- Profile fields added later (020 `auth`, 025/026/032 fields) get their defaults on import.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- `quick-xml` with DTD handling off (MIT); the command line is split by the import's own lexer (no crate).

## 11. QA Notes

- Import a real AnyConnect profile from a work Mac and the command line you use today → the
  previews match; import → Profiles appear in the menu; connecting asks for the password and
  pin as for a new Profile.

## 12. Story Points / Estimate

- 5

## 13. Testing Requirements

### Desktop

- [ ] XML fixture → candidates and `Not imported` items.
- [ ] Command-line table: each supported form and each skipped flag.
- [ ] Secret-bearing flags never stored, shown or logged (planted values + `capture_logs()`).
- [ ] 001 validation failures listed per field.
- [ ] Preview → Import writes exactly the checked ones; clashes renamed; Cancel writes nothing.
- [ ] Each Guard shape refused or neutralized.
- [ ] Parsers tested in `ocui-core`; UI thread: parsing and file reads on a worker.

## 14. Spec Reference Summaries (Pre-fetched)

- §F17: import Profiles from AnyConnect XML / openconnect command lines.
- §F2: Profiles have name, server URL, protocol, username, auth group, options.
- AGENTS.md: validate at the boundary; files from outside are external input.
