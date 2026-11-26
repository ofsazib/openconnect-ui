# 033 — development plan

Task: [Desktop] Import Profiles from AnyConnect XML and openconnect command lines · branch
`task/033-import-profiles-from-anyconnect-xml-and-openconnect-command-lines` · run: quick ·
security_sensitive · plan review: yes.

## Decisions for plan review

The task doc leaves these open, or the current code or openconnect itself makes its literal text
unworkable. **Q1–Q3 need a ruling** (`implementer-rare.md` → _Clarifications_: not guessed); the
_Built_ column is what the build does if the ruling confirms it. The rest are the plan's choices.

| #   | Question | Built | Why | Rows |
| --- | --- | --- | --- | --- |
| Q1  | **Username.** 001's `Username` is required (1–256 chars, `Reason::Empty` on `""`). AnyConnect `HostEntry` has no username and many command lines have no `-u`, so a literal "every candidate through `ProfileFields::parse`" puts every such candidate in `Not imported` as `username: empty`, which contradicts AC1 ("3 host entries … yields 3 candidates"). | At Read, a candidate is checked field by field with 001's own types in `ProfileFields::parse`'s key order (`ProfileName`, `ServerUrl`, `Protocol`, `Username` only when the source gave one, `AuthGroup`, `ReconnectTimeout`, `Fingerprint`): `import::check_candidate`. The sheet has one text field `Username for Profiles without one`; `Import` is enabled only when every checked candidate has its own username or that field passes `Username::try_from` (inline error otherwise). At Import every checked input (username filled) goes through `ProfileFields::parse` again inside 001's `add_many` (the authoritative check). Alternative if refused: candidates without a username go to `Not imported` as `username: empty` (then AC1's fixture must carry usernames, which AnyConnect XML can't). | AC1, AC4, 001 §6 | T35, T55, T65 |
| Q2  | **`-g` and `UserGroup`.** In openconnect 9.21 (`openconnect --help`) `-g` is `--usergroup` ("Set path of initial request URL"); `--authgroup` has no short form. AnyConnect's XML `UserGroup` is the group-URL path too (openconnect's own `--xmlconfig` reader appends it to the host address, as far as I know; unverified). The task maps `-g/--authgroup` and `UserGroup` to `auth_group`, which would send a URL path as a login-form group. | **As the task doc says** (not guessed away): `--authgroup` → `auth_group`; `-g` / `--usergroup` → `auth_group`; XML `UserGroup` → `auth_group`. Proposed instead (needs the ruling and the §2 Doc-fix rows D2a–D2b): `--authgroup` → `auth_group`; `-g` / `--usergroup X` and XML `UserGroup X` → appended to the server URL as the path `/X` (001's `ServerUrl` path grammar validates it; an entry whose `HostAddress` already has a path keeps its own and lists `UserGroup` as not imported). | correct openconnect semantics | T20, T01 |
| Q3  | **`--server=SERVER`** (openconnect's other way to name the server) is not in §2's closed list. | Skipped by name (`--server`), as §2's closed list says; a line that names its server only by `--server` is refused `no server` (Known limit 11). Proposed: count `--server` as the one server (two servers in total → `more than one server`). | §2 closed list | T23 |
| D4  | New crates | `quick-xml` `0.41.0` (MIT; already in `Cargo.lock` through `wayland-scanner`, so no new version) with default features off (no `encoding`, no `serialize`); `shell-words` `1.1.1` (MIT/Apache-2.0; new). Both named in §10. No ADR: the decisions README's three conditions don't hold (a parser crate behind one module is easy to swap), and earlier crates (`idna`, `exacl`, `uuid`) came in the same way; reasons go in the PR. `make security` (cargo deny) checks both licences. | §10, deny.toml | T80 |
| D5  | What "DTDs, entities and external references refused" covers | Closed allow-list of quick-xml events: `Decl` (before the root only), `Start`, `End`, `Empty`, `Text`, `CData`, `Comment`, `GeneralRef` of `lt gt amp apos quot` or a character reference that resolves to a char other than NUL, `Eof`. `DocType` → `Dtd`; any other `GeneralRef` → `Entity`; `PI` (e.g. `xml-stylesheet href=…`) → `ExternalReference`; a quick-xml error → `Malformed`. Every refusal refuses the whole input. Attributes (`xmlns`, `xsi:schemaLocation`) are never read, so a schema URL is neither fetched nor refused. The parser takes `&[u8]` and has no file, network or process call (by construction). | §2, §8b | T09, T10 |
| D6  | Flags outside the mapped list whose arity is unknown | A closed table `OPTIONS` of openconnect 9.21's options (`openconnect --help`, each with `takes_value` and its short form). An option not in the table is **assumed to take a value** (fail-closed): `--x=v` drops `v`; `--x v` consumes and drops `v` when it does not start with `-`; an unknown short letter consumes the rest of its cluster or the next token. So a secret value after an unknown flag never becomes the server. | §2 "values never read or shown" | T21, T22, T28 |
| D7  | `--servercert` with a non-`pin-sha256:` value (`sha256:…`, `sha1:…`) | The flag is skipped by name (reason `only pin-sha256 values are imported`), the candidate kept without a fingerprint. A `pin-sha256:` value goes to 001's `Fingerprint` (a refusal → the candidate in `Not imported` with `server_fingerprint: bad format`). | §2 "(a `pin-sha256:` value)" | T29 |
| D8  | File picker filter | `NSOpenPanel` (one file, no directories) with `setAllowedFileTypes(["xml"])` (`#[allow(deprecated)]` with a reason: `allowedContentTypes` needs a new `objc2-uniform-type-identifiers` 0.3 crate). The filter is UX only; the parser's limits are the guard. `runModal` on the main thread, as 009's Quit alert does. | §4c | T67 |
| D9  | Where clash renaming happens | `import::import_names(existing, names)` (pure): the preview shows its output over the window's list; the worker runs it again over the store's current list just before `add_many`, so the saved names match the file at write time. | §2 | T36, T60 |
| D10 | "one save" | New 001 call `ProfileStore::add_many(&[ProfileInput]) -> Result<Vec<ProfileId>, StoreError>`: validates every input (`ProfileFields::parse`), checks unique names against the list and within the batch, checks the cap, then one `commit` (one temp file + rename). All or nothing; an empty slice writes nothing. | §2, AC5 | T40 |
| D11 | The pasted text holds secrets the user didn't mean to import | The paste box is a `PasswordBuffer` (zeroized on every edit and drop; not masked); `Read` moves its text into `PastedText(SecretString)` (redacted `Debug`) in the job and clears the box. The split tokens are plain `String`s dropped at the end of the parse (Known limit 5). | §8b, invariant _Secure storage_ | T51, T22 |
| D12 | Sheet modality | While the sheet is open the reducer passes only `Import(_)`, `Worker`, `Active` (closed allow-list, exhaustive `match`, like the prompt filter); `CloseRequested` is ignored until `Cancel`. While the Import write runs (`busy`), `Import(Cancel)` is off the list too (the write can't be recalled). | 011's filter tables | T56 |
| D13 | Limits the task doesn't fix | Element depth ≤ 32 (33 → `TooDeep`); `Not imported` ≤ 200 rows, then one `… and N more` row; `Find` reads ≤ 32 `.xml` files per folder, sorted by name; ≤ 100 candidates in total after merging (the rest → `Not imported`, `more than 100 Profiles`). Shown element and unknown-flag names are cut to 64 chars. | resource bounds | T08, T12, T46 |
| D14 | `Not imported` text of a 001 refusal | `<field key>: <001 reason>` from `Field::key` and `Reason`'s `Display`, e.g. `server_url: scheme is not https` (the AC's `server: http:// not allowed` is its "e.g."; Doc-fix row D14). | AC4 | T05, T30 |
| D15 | Name of a command-line candidate | The authority (`host[:port]`) of the validated `ServerUrl`, cut to 64 chars; XML: `HostName`. | §2 needs a name | T31 |
| D16 | `Find` sources | Exactly `/opt/cisco/secureclient/vpn/profile` and `/opt/cisco/anyconnect/profile` (`import::CISCO_PROFILE_DIRS`), non-recursive; an entry is read only when `symlink_metadata` says regular file and its extension is `xml` (ASCII case-insensitive). No folder, no readable folder or no such file → `No AnyConnect profiles found`. | §2, §4c OS states | T46 |
| D17 | Exact duplicates (the same profile in both Cisco folders) | A candidate whose whole input equals an earlier one → `Not imported` (`same as an earlier entry`). | Find reads two folders | T13 |

## Architecture & Design

### Modules and types

OS-neutral core (`crates/core`, no OS crate, tests run anywhere):

- `ocui_core::import` (new, `pub mod import` in `lib.rs`):
  - `mod.rs` — consts `MAX_XML_BYTES = 1_048_576`, `MAX_HOST_ENTRIES = 100`, `MAX_XML_DEPTH = 32`,
    `MAX_PASTE_BYTES = 4096`, `MAX_NOT_IMPORTED = 200`, `MAX_SHOWN_CHARS = 64`,
    `MAX_DIR_FILES = 32`, `CISCO_PROFILE_DIRS: [&str; 2]`. Types:
    - `ImportReport { candidates: Vec<Candidate>, not_imported: Vec<NotImported> }` (+ `merge`, cap
      and dedupe in one function `push_candidate`).
    - `Candidate { input: ProfileInput }` (`username == ""` when the source gave none;
      `has_username()`); `Debug` through `ProfileInput`'s redacted `Debug`.
    - `NotImported { item: Item, why: Why }`. `Item` (closed): `Element(Shown)`,
      `EntryElement { entry: Shown, element: Shown }`, `Entry(Shown)`, `Flag(FlagName)`,
      `CommandLine`, `File(Shown)`, `More(usize)`. `Why` (closed): `UnsupportedElement`,
      `UnsupportedOption`, `SecretOption`, `NotPinSha256`, `MissingValue`, `RepeatedElement`,
      `NestedElement`, `Invalid(FieldError)`, `Duplicate`, `OverCap`, `FileRefused(ImportError)`.
    - `Shown` — text from the input shown in the sheet: control chars replaced by U+FFFD, cut to
      64 chars; `Debug` prints `Shown(<n> chars)`.
    - `FlagName` — `Known(&'static str)` (the long name from `OPTIONS`; no input text) or
      `Unknown(Shown)` only when the token before `=` matches `--[a-z0-9][a-z0-9-]*` or
      `-[A-Za-z0-9]` (checked char by char), else `Unrecognised` (shown `an unrecognised option`).
    - `ImportError` (closed, `thiserror`, no input text in any variant): `TooLarge`,
      `NotUtf8`, `Dtd`, `Entity`, `ExternalReference`, `TooDeep`, `TooManyEntries`,
      `NotAnyConnectProfile`, `Malformed`, `ControlChar`, `MissingQuote`, `Empty`, `NoServer`,
      `MoreThanOneServer`, `NotRegularFile`, `Io(io::ErrorKind)`, `NoCiscoProfiles`.
    - `ImportSource` (closed): `File(PathBuf)` (`Debug`: `File(<path>)` redacted — paths hold the
      home folder), `Cisco`, `Text(PastedText)`. `PastedText(SecretString)`, `Debug` redacted.
  - `xml.rs` — `parse_anyconnect(bytes: &[u8]) -> Result<ImportReport, ImportError>`.
  - `cmdline.rs` — `parse_command_line(text: &str) -> Result<ImportReport, ImportError>`; the
    `OPTIONS` table (`struct Opt { long: &'static str, short: Option<char>, value: bool, kind:
    Kind }`, `Kind` closed: `Protocol`, `User`, `AuthGroup`, `ServerCert`, `ReconnectTimeout`,
    `Secret`, `Other`); `SECRET_PREFIXES = ["--passwd", "--cookie", "--token-secret", "--script"]`
    for unknown long flags.
  - `check.rs` — `check_candidate(&ProfileInput, has_username: bool) -> Result<(), FieldError>`.
  - `names.rs` — `import_names(existing: &[Profile], names: &[ProfileName]) -> Vec<Option<ProfileName>>`
    (`<name>`, else `<name> (imported)`, `<name> (imported 2)` …, base cut to fit 64 chars,
    case-folded through `ProfileName::key`; `None` when no name in `1..=MAX_PROFILES+1` fits).
  - `files.rs` (`#[cfg(unix)]`, std::fs like 001's store) — `read_xml_file(&Path)`,
    `find_cisco_in(&[&Path])`, `read_source(ImportSource) -> Result<ImportReport, ImportError>`.
- `ocui_core::profile::store` — `ProfileStore::add_many` (D10); a `#[cfg(test)] saves: usize`
  counter bumped in `commit`, so a test proves "one save".
- `ocui_core::settings_model::import` (new) — `ImportSheet` (the sheet's state: `report`,
  `checked: Vec<bool>`, `status: SheetStatus { Idle, Reading, Refused(ImportError), Done }`,
  `paste: PasswordBuffer`, `username: String`, `read_seq: u64`, `error: Option<String>`),
  `ImportMsg` (closed: `ChooseFile`, `FileChosen(Option<PathBuf>)`, `Find`, `Read`,
  `Toggle(usize, bool)`, `Import`, `Cancel`), `ImportView` (rows, not-imported rows, texts,
  enabled flags), `ImportEdit { paste: Secret<'_>, username: Text<'_> }` (011's in-place edit
  rule). Texts in `settings_model::text` (closed tables over `ImportError` and `Why`).
- `ocui_core::settings_model` (011) — `SettingsMsg::{OpenImport, Import(ImportMsg)}`,
  `SettingsEffect::ChooseFile`, `Job::{ReadImport { seq, source }, Import { inputs }}`,
  `Outcome::{ImportRead { seq, result }, Imported(Vec<ProfileId>), ImportRefused(StoreError)}`,
  `SettingsView::{import, import_tooltip, sheet: Option<ImportView>}`, `SettingsState::import_edit()`.
  Each filter `match` gets the new variants placed explicitly (compile-time closed lists).

Agent (`crates/agent`):

- `runtime/settings_worker.rs` — `ProfileRepo::add_many` (StoreRepo forwards with `off_main()`,
  UnavailableRepo → `ReadOnly`); `WorkerCore::run` arms: `ReadImport` →
  `crate::platform::debug_assert_off_main("import read")` then `import::read_source` (no repo,
  no Keychain call); `Import { inputs }` → `import_names` over `repo.list()` → `repo.add_many`
  (no Keychain call, no retry-list run). Log events `import_read` (`source` = `file|cisco|paste`,
  `candidates`, `not_imported`, `refused` = the error's kind tag) and `import_saved`
  (`count`, `profile_ids`) / `import_refused` (`error` kind tag). No name, server, path, flag or
  value in a log field.
- `ui/controller.rs` — `Desktop::choose_xml_file(&self) -> Option<PathBuf>`;
  `SettingsEffect::ChooseFile` → `desktop.choose_xml_file()` → `SettingsMsg::Import(FileChosen(_))`.
  `Imported` results reach the menu through the existing `on_settings_done` (§9b).
- `platform/macos.rs` — `MacDesktop::choose_xml_file` (`NSOpenPanel`, D8). `Cargo.toml`:
  `objc2-app-kit` features `NSOpenPanel`, `NSSavePanel`, `NSPanel`, `NSWindow`; `objc2-foundation`
  `NSArray`.
- `ui/settings_view.rs` — `Import…` button under the list; the sheet as an egui `Modal`
  (`settings_import`): `Choose AnyConnect file…`, `Find AnyConnect profiles`, the paste box
  (multi-line, label `openconnect command line`) and `Read`, a status line, the
  `Username for Profiles without one` field, the preview `Grid` with header row
  `Import | Name | Server | Protocol | Username | Auth group` (checkbox AccessKit label = the
  shown Profile name), the `Not imported` heading and `Grid` with header `Item | Reason`, the cap
  note, `Import` and `Cancel`.

### Threads

| Work | Thread |
| --- | --- |
| Sheet state, view, `NSOpenPanel.runModal` | main (event loop) |
| File reads, folder listing, both parsers, `import_names`, `add_many` | `settings-worker` (011's thread, one job at a time) |
| Results | `UiMsg::SettingsDone` through the `UiSink` (event-loop proxy) |

### IPC messages

None: nothing reaches the Helper; nothing is executed.

## Guards

| Guard | Mechanism | Invariant | Threat line | Closed allow-list | Default branch (refuses) |
| --- | --- | --- | --- | --- | --- |
| G1 XML parser (`xml.rs`) | quick-xml's own tokenizer (parsed structure, rule 2); an exhaustive `match` on `Event` with no wildcard arm; byte cap before parsing; depth and entry counters | Only `HostName`, `HostAddress`, `UserGroup` text of `AnyConnectProfile/ServerList/HostEntry` leaves the file, and only through 001's types | Protects against resource exhaustion (billion laughs, huge, deep, many entries), external fetches (DTD, external entity, PI href) and values that bypass 001. Doesn't protect against a valid-but-wrong server the user then connects to (they review the preview) | Events of D5; root local name `AnyConnectProfile`; mapped elements `ServerList`, `HostEntry`, `HostName`, `HostAddress`, `UserGroup` (local names) | Unknown `Event` kind → no wildcard, compile error on a new quick-xml variant; `DocType` → `Dtd`; other `GeneralRef` → `Entity`; `PI` → `ExternalReference`; any other element → `Not imported` by name, its content never read. Unknown-construct test: a fixture element `<T33Probe>` defined in the test |
| G2 Command-line parser (`cmdline.rs`) | `shell-words` split (no expansion, no execution); a closed `OPTIONS` table lookup by exact name; positional count | Only the values of `--protocol`, `-u/--user`, `--authgroup` (and `-g/--usergroup`, Q2), `--servercert` (pin), `--reconnect-timeout` and the one positional server are read; every other token is dropped or listed by name | Protects against secret values shown/stored (`--passwd*`, `--cookie*`, `--token-secret`, `--script*`, `-p`, `-F`, `--mca-key-password`), shell metacharacters executing (`$(id)`, backticks, `;`), oversize and NUL input. Doesn't protect against a secret the user typed as the server or username (it lands in that field and the preview shows it) | The mapped kinds above, `--` and one positional | An option not in `OPTIONS` → listed by name, assumed to take a value (D6); an unknown short letter → same. Unknown-construct test: `--t28-probe SECRET vpn.example.com` and `-Ü` defined in the test |
| G3 Boundary checks | `check_candidate` (001's types) at Read; `ProfileFields::parse` in `add_many` at Import | No candidate is saved that 001 refuses | Values that bypass 001 | 001's grammars | Any `FieldError` → `Not imported` / `ImportRefused` |
| G4 Sheet message filter | exhaustive `match` over `SettingsMsg` (011 pattern) | While the sheet is open nothing else in the window changes; a running Import write can't be cancelled | UI races (Save, Delete, Close during an import) | `Import(_)`, `Worker`, `Active` (sheet open); 011's busy list plus nothing new except `Worker` | Every other variant → ignored, state unchanged (no wildcard arm) |

## Test Table

Status `planned` throughout (plan stage). Test names are behavioural; file paths in _Step-by-Step_.

| source | test | red → green assertion | status |
| --- | --- | --- | --- |
| AC1, §13 "XML fixture" | T01 `anyconnect_fixture_yields_three_candidates` | fixture `three_hosts.xml` (xmlns, `xsi:schemaLocation`, `ClientInitialization`, entry 2 with `PrimaryProtocol`) → exactly 3 `ProfileInput`s (name, `https://…` server, `protocol: Some("anyconnect")`, username `""`, auth group `Some`/`None`, rest default) and `Not imported` exactly `[Element(ClientInitialization) UnsupportedElement, EntryElement(<entry 2>, PrimaryProtocol) UnsupportedElement]` | planned |
| §2 namespaces ignored | T02 `prefixed_names_parse_like_plain` | same fixture with `ac:` prefixes → same report | planned |
| §8 path/port | T03 `host_address_path_and_port_kept` | `vpn.example.com:8443/grp` → server `https://vpn.example.com:8443/grp` | planned |
| §8 HostName only | T04 `host_name_only_entries_validated` | `vpn2.example.com` → candidate with that server; `Corp VPN` → `Entry(Corp VPN)` `Invalid(server_url, Whitespace)` | planned |
| AC4, §13 "validation per field" | T05 `xml_field_refusals_listed_per_field` | table: `http://x` → (server_url, Scheme); 65-char HostName → (name, TooLong); 129-char UserGroup → (auth_group, TooLong); `-x` HostAddress → (server_url, LeadingDash); text `server_url: scheme is not https` | planned |
| AC6, §8b 2 MiB | T06 `xml_size_boundary` | 1 048 576 bytes → `Ok`; 1 048 577 and 2 MiB → `Err(TooLarge)` | planned |
| AC6, §8b 101 entries | T07 `host_entry_cap` | 100 → 100 candidates; 101 → `Err(TooManyEntries)` | planned |
| §8b deep nesting | T08 `depth_cap` | depth 32 → `Ok`; 33 and 10 000 → `Err(TooDeep)` | planned |
| AC6, §8b billion laughs / XXE / DTD URL | T09 `dtd_entity_and_external_refused` | billion laughs, `<!ENTITY x SYSTEM "file:///etc/passwd">`, `<!DOCTYPE p SYSTEM "http://127.0.0.1:9/x.dtd">`, parameter entity → `Err(Dtd)`; `&x;` without DTD → `Err(Entity)`; `&#0;` → `Err(Entity)`; `<?xml-stylesheet href="http://…"?>` → `Err(ExternalReference)`; `&amp;` and `&#x41;` in HostName → resolved `&`, `A` | planned |
| §8b, G1 default | T10 `malformed_and_foreign_xml_refused` | root `Foo` → `NotAnyConnectProfile`; mismatched end → `Malformed`; UTF-16 bytes → `NotUtf8`; UTF-8 BOM → `Ok`; `<T33Probe>` under root → `Not imported` by name, its children not listed | planned |
| G1 entry shapes | T11 `entry_shape_refusals` | two `HostAddress` → `Entry RepeatedElement`; `<HostName>a<b/>c</HostName>` → `NestedElement` | planned |
| D13 | T12 `not_imported_list_capped` | 250 distinct unmapped elements → 200 rows + `More(50)` | planned |
| D17 | T13 `exact_duplicate_entries_skipped` | second identical entry → `Entry Duplicate` | planned |
| app.md parser rule | T14 `xml_parser_never_panics` (proptest) | arbitrary ≤ 4 KiB bytes and mutated fixtures → no panic; every `Ok` candidate passes `check_candidate` | planned |
| AC2, §13 "command-line table" | T20 `supported_command_line_forms` | table (line → `ProfileInput` + `Not imported`): bare `openconnect vpn.example.com`; leading `sudo`; `/opt/homebrew/bin/openconnect`; `--protocol=gp` / `--protocol gp`; `-u alice` / `-ualice` / `--user=alice` / `--user alice`; `--authgroup=Staff`; `-g Staff` / `--usergroup Staff` (Q2 ruling decides the field); `"Alice Smith"`, `'Two Words'`, `Two\ Words`; `--servercert pin-sha256:…=` / `=` form; `--reconnect-timeout 60` / `=60`; cluster `-bvu alice` (`-b`, `-v` listed); `-- vpn.example.com`; `\`+newline continuation; CRLF | planned |
| AC2, §13 skipped flags | T21 `every_unmapped_option_listed_by_name_only` | loop over every `OPTIONS` row not mapped (class sweep): `<flag> PLANTED-021 vpn.example.com` (value form per row) → one candidate, `Flag(Known(long))` listed, `PLANTED-021` in no `Debug`/`Display` of the report | planned |
| AC3, §13 secrets | T22 `secret_option_values_never_stored_shown_or_logged` | `--passwd-on-stdin`, `--cookie=S`, `-C S`, `--cookie-on-stdin`, `--token-secret S`, `--script=S`, `-s S`, `-S`, `-p S`, `--key-password=S`, `--mca-key-password S`, `-F f:p=S`, unknown `--passwd S`, `--passwdx=S`, `--cookiejar S` (S = `PLANTED-SECRET-033`) → report, `SettingsView`/`ImportView` strings, `capture_logs()` text (positive control `import_read` present) and, in T65, `profiles.toml` hold no `PLANTED-SECRET-033`; the server is `vpn.example.com` | planned |
| §8 two servers, Q3 | T23 `server_count_refusals` | `a.example b.example` → `Err(MoreThanOneServer)`; none → `Err(NoServer)`; `--server=a.example` alone → `Err(NoServer)` + listed (Q3 as built) | planned |
| §8b `$(id)`, backticks, `;` | T24 `shell_metacharacters_stay_literal` | `'$(touch <tmp>/pwned).example.com'` → `Invalid(server_url, BadHost)`, `<tmp>/pwned` absent; `-u '$(id)'` → username `$(id)`; `` -u `id` `` → username `` `id` ``; `vpn.example.com; rm -rf /` → `Err(MoreThanOneServer)` | planned |
| §8b 5 KiB, NUL | T25 `paste_size_and_control_chars` | 4096 bytes → parsed; 4097 and 5 KiB → `Err(TooLarge)`; `\0`, `\x1b`, lone `\r` → `Err(ControlChar)`; `\t`, `\n`, `\r\n` accepted | planned |
| §8b server `-x` | T26 `dash_server_refused` | `openconnect -- -x` → `Invalid(server_url, LeadingDash)`; `openconnect -x` → `-x` (`--xmlconfig`) `MissingValue`, `Err(NoServer)` | planned |
| G2 split errors | T27 `quote_and_empty_refusals` | `--user "alice` → `Err(MissingQuote)`; `""`, `sudo`, `sudo openconnect` → `Err(Empty)` / `Err(NoServer)` | planned |
| G2 default (rule 5) | T28 `unknown_options_fail_closed` | `--t28-probe SECRET vpn.example.com` → `Err(NoServer)` (value consumed), `Flag(Unknown(--t28-probe))`; `--t28-probe=SECRET vpn.example.com` → candidate; `-Ü x vpn.example.com` → `Flag(Unrecognised)`; abbreviated `--prot=gp` → listed, protocol default; `SECRET` never shown | planned |
| D7 | T29 `servercert_values` | `sha256:abcd` → `Flag(--servercert) NotPinSha256`, candidate without fingerprint; `pin-sha256:bad` → `Invalid(server_fingerprint, BadFormat)` | planned |
| AC4 | T30 `command_line_field_refusals` | `--protocol openvpn` → (protocol, NotInList); `--reconnect-timeout x` → (reconnect_timeout_secs, BadFormat); `=9` → OutOfRange; `http://a` → (server_url, Scheme) | planned |
| D15 | T31 `command_line_candidate_name` | `https://vpn.example.com:8443/x` → name `vpn.example.com:8443`; 100-char host → 64 chars | planned |
| app.md parser rule | T32 `command_line_parser_never_panics` (proptest) | arbitrary ≤ 4096-byte strings → no panic; every candidate passes `check_candidate` | planned |
| Q1, AC4 | T35 `check_candidate_matches_001` | over 001's `test_shapes` tables: with a username, `check_candidate` == `ProfileFields::parse(..).map(drop)`; without, the first non-username refusal in key order | planned |
| AC5 clashes | T36 `clash_names` | existing `Work` → `Work (imported)`; `Work (imported)` too → `Work (imported 2)`; `work`/`WORK` case-folded; batch `VPN`,`vpn` → `VPN`,`vpn (imported)`; 64-char base → cut, total 64; free name unchanged | planned |
| AC5 one save, external failure | T40 `add_many_is_one_save_all_or_nothing` | 3 inputs → 3 ids, `saves == 1`, file lists them; failure at `Rename` → `Io`, file and list unchanged; 98 + 3 → `TooManyProfiles`, 98 + 2 → ok; name clash with list or within batch → `Invalid(name, NotUnique)`; bad field → `Invalid`; `[]` → `Ok([])`, `saves == 0`, no file created; read-only → `ReadOnly` | planned |
| §4c file reads, external failure | T45 `read_xml_file_limits` | regular file → report; `set_len(MAX+1)` sparse → `TooLarge` before reading; dir → `NotRegularFile`; missing → `Io(NotFound)` | planned |
| §4c OS states, D16 | T46 `find_in_cisco_folders` | both missing / mode 000 / empty / only `.txt` → `Err(NoCiscoProfiles)`; `a.xml`, `B.XML`, `c.txt`, dir `d.xml`, symlink `e.xml` → reads `a.xml`, `B.XML` only, in order; a bad file → `File(name) FileRefused(Dtd)`; 33 files → 32 read; same profile in both → `Duplicate` | planned |
| §2 sheet, UI states | T50 `import_button_states` | `view.import` true when editable and < 100; false at 100 (tooltip `At most 100 Profiles`), read-only, busy, prompt open, dirty-free not required | planned |
| §2 Read, D11 | T51 `read_sends_job_and_clears_paste` | `Read` → one `Run(ReadImport{seq:1, Text})`, paste box empty, status `Reading`; `ImportRead{seq:1}` → rows; valid candidates checked | planned |
| AC5 checked only | T52 `import_sends_exactly_the_checked` | 3 rows, uncheck row 2 → `Job::Import` inputs = rows 1, 3 (usernames filled); 0 checked → `Import` disabled, message ignored | planned |
| AC5 Cancel | T53 `cancel_writes_nothing` | `Cancel` → no effect, sheet closed; `Cancel` while reading → later `ImportRead` ignored (sheet stays closed); a new `Read` makes the older seq's result ignored | planned |
| §8 cap | T54 `cap_offers_only_what_fits` | 98 existing, 3 candidates → 2 checked, row 3 checkbox disabled, note `Only 2 more Profiles fit (at most 100)`; checking row 3 ignored | planned |
| Q1 | T55 `shared_username_rules` | candidate without username, field empty → `Import` disabled, text `Enter a username for 1 Profile`; field `-x` → `Must not start with "-"`; `bob` → enabled, inputs carry `bob`; a candidate's own username kept | planned |
| G4, state matrix | T56 `sheet_message_filter_matrix` | parametrized over sheet states {closed, idle, reading, preview, importing} × every `SettingsMsg`/`ImportMsg` variant: allowed ones act, others leave `view()` and effects unchanged | planned |
| AC5, §9b | T57 `import_result_handling` | `Imported([3 ids])` → sheet closed, list has them, banner `Imported 3 Profiles`, editor selection and form unchanged; `ImportRefused(Io)` → sheet open, error `Not imported: cannot write profiles.toml`, list unchanged | planned |
| texts | T58 `import_texts_closed_tables` | each `ImportError` → its fixed message (`No AnyConnect profiles found` for `NoCiscoProfiles`); each `Why` → its text; no text holds a value | planned |
| AC5 preview names | T59 `preview_shows_renamed_names` | existing `Work` + candidate `Work` → row name and checkbox label `Work (imported)` | planned |
| §13 "nothing until Import", §2 one save | T60 `worker_import_jobs` (agent `tests/settings_worker.rs`) | `ReadImport` (file, cisco dirs injected, paste) → zero repo writes; `Import` → `add_many` once with renamed inputs; refusal → `ImportRefused`, zero writes; zero Keychain calls for both; `capture_logs()` has `import_read`/`import_saved` with counts and ids, no name/server/path/secret | planned |
| §13 UI thread | T61 `import_reads_run_off_main` | the real `SettingsWorker` sends `ImportRead` back from `settings-worker`; `off_main_thread` harness: the worker's `ReadImport` arm called on the real main thread panics `import read on the main thread` (debug) | planned |
| general.md UI thread | T62 `stalled_worker_keeps_sheet_responsive` | `Gate`d repo holds the worker; `handle(Import(Read))` returns at once, `view().sheet.status == Reading`, `Cancel` still closes the sheet; releasing the gate delivers a result the closed sheet ignores | planned |
| AC5, §9b, §13 flow | T65 `import_flow_through_controller` | Settings → `OpenImport` → `ChooseFile` (fake desktop returns the fixture) → preview → uncheck one → `Import` → `profiles.toml` holds exactly the 2 checked (renamed), menu profiles refreshed; second run with `Cancel` → file bytes unchanged | planned |
| §13 hostile shapes through the app | T66 `hostile_inputs_through_controller` | billion-laughs fixture via the picker → sheet message `This file has a DTD …`, file bytes unchanged; secret paste (T22 set) → `PLANTED-SECRET-033` absent from `profiles.toml`, view and logs | planned |
| §4c picker | T67 `choose_file_effect_calls_desktop` | `ChooseFile` → fake `choose_xml_file` called once; `None` → no job, sheet unchanged | planned |
| §4c a11y | T70 `import_sheet_controls_labelled` (kittest) | labels `Import…`, `Choose AnyConnect file…`, `Find AnyConnect profiles`, `openconnect command line`, `Read`, `Username for Profiles without one`, `Import`, `Cancel`; headers `Name`, `Server`, `Protocol`, `Username`, `Auth group`, `Item`, `Reason` present; each checkbox's label = its row's Profile name | planned |
| §2 sheet clicks | T71 `import_sheet_clicks_send_messages` (kittest) | clicking a checkbox → `Toggle(i, false)`; `Import` → `Import`; `Cancel` → `Cancel`; `Read` → `Read` | planned |
| platform | T75 `MacDesktop::choose_xml_file` | N/A — an app-modal `NSOpenPanel` needs a person to pick a file; the adapter is ≤ 20 lines read in review (app.md: platform/ thin, outside coverage); the path it returns goes through T45's checks; QA §11 covers it | N/A — modal AppKit panel |
| invariants: No secrets / deps | T80 `make security` | gitleaks, cargo deny (licences of `quick-xml`, `shell-words`), advisories clean | planned |
| invariant Deny by default | — | N/A — single-user local app; no roles or permissions; the sheet opens only from the existing Settings window | N/A — no roles |
| invariant Helper command set, Local IPC | — | N/A — no IPC message added or changed | N/A — no IPC change |
| general.md Concurrency | — | N/A — every import read and write runs on the one `settings-worker` thread in job order, with 011's Save/Delete/Duplicate; no second writer of `profiles.toml` exists; the overlap a user can cause (Save during import) is refused by G4 (T56) | N/A — single worker |
| general.md OS events | — | N/A — the task handles no sleep/wake, network change or second instance | N/A |
| §8 Known limit 2 (no password/pin on import) | T65 | imported Profiles' Keychain: zero `set` calls (recording store) | planned |

## Threat & Probe Matrix

Test these first.

| probe | expected | test |
| --- | --- | --- |
| billion laughs, XXE `file:///etc/passwd`, DTD URL, parameter entity | `Dtd`, nothing read or fetched, `/etc/passwd` text absent | T09 |
| `&xxe;` without DTD, `&#0;`, PI with href | `Entity` / `ExternalReference` | T09 |
| 1 MiB + 1, 101 entries, depth 33, 10 000 nested | refused whole | T06–T08 |
| UTF-16, BOM, wrong root, mismatched tags | `NotUtf8` / ok / `NotAnyConnectProfile` / `Malformed` | T10 |
| unknown element with a child `HostEntry` | the element listed, its `HostEntry` not imported | T10 |
| secret flags in every form (long, short, `=`, cluster `-vC S`, unknown prefix) | names only; values nowhere | T21, T22, T28 |
| unknown flag swallowing the server | `NoServer`, never a secret as server | T28 |
| `$(…)`, backticks, `;`, `|`, `&&` | literal; refused by count or by 001 | T24 |
| NUL, ESC, lone CR, 4097 bytes | refused | T25 |
| `--` then `-x` | 001 `LeadingDash` | T26 |
| Cancel during read; stale read result; Import while busy; Save/Delete/Close with sheet open | ignored, nothing written | T53, T56, T62 |
| 100 Profiles; 98 + 3 | Import… disabled; only 2 checkable | T50, T54 |
| clash inside batch and with list, 64-char names | renamed, ≤ 64 chars, unique | T36, T59 |
| store write failure at Import | nothing written, sheet keeps its rows | T40, T57 |
| symlink / dir / sparse 2 GiB file in Cisco folder | skipped / `TooLarge` before read | T45, T46 |

State matrix (security_sensitive): sheet state × message — closed / idle / reading / preview /
importing × `OpenImport`, `ChooseFile`, `FileChosen`, `Find`, `Read`, `Toggle`, `Import`,
`Cancel`, `Worker(ImportRead current|stale)`, `Worker(Imported|ImportRefused)`, `Select`, `Add`,
`Save`, `DeleteClicked`, `CloseRequested`: T56 (one parametrized table).

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| 001 `add` / `update` / `delete` / `duplicate` (Settings worker) | write `profiles.toml` | yes: same worker thread, jobs in order; G4 stops them while the sheet is open | T56 |
| 001 `reload` at Settings open (`Job::Load`) | replaces the list | yes: `Imported` result carries the post-save list | T57 |
| Menu `set_profiles` (009, `on_settings_done`) | derived menu list | yes: `Imported`'s `JobResult.list` takes the existing path | T65 |
| Startup `profiles::menu_profiles` | reads `profiles.toml` | read-only; unchanged | — |
| Keychain retry list (`StaleItem`, `is_live`) | Keychain items by Profile id | not touched: import makes fresh v4 ids and calls no Keychain API; the retry list runs only on Save/Delete/Forget | T60 (zero Keychain calls) |
| 020/025/026/032 later fields | `ProfileInput` defaults | by construction `..ProfileInput::default()` | T01 asserts defaults |

## Outbound order

N/A — no external call or job: the one write is the local store's single save, and `add_many`
validates every input before it (T40).

## Known limits

1. One command per paste; `sudo`'s own options (`sudo -E openconnect …`) aren't recognised (they become openconnect arguments, usually refused).
2. getopt's abbreviated long options (`--prot=gp`) are not recognised: listed by name as unknown; an unknown option is assumed to take a value, so `--unknown vpn.example.com` is refused `no server`.
3. `OPTIONS` is openconnect 9.21's `--help` list (checked on this host); options of other versions are unknown options.
4. XML: UTF-8 only; processing instructions, DTDs and entities other than the five predefined ones and character references refuse the whole file.
5. The paste box and the job's text are zeroized (`PasswordBuffer`, `SecretString`); the `shell-words` tokens and egui's input events are plain `String`s dropped without zeroizing.
6. `NSOpenPanel.runModal` stops the event loop while the panel is open (as 009's Quit alert does).
7. `Find` reads at most 32 `.xml` files per folder; `Not imported` shows at most 200 rows.
8. Imported Profiles have no stored password or pin; the first connect asks (task §8 KL2).
9. `--servercert` values other than `pin-sha256:` are not imported.
10. Q1/Q2 as built: a shared username for candidates without one; `-g`/`UserGroup` → `auth_group` (see Q2).
11. `--server=SERVER` is listed as not imported (Q3).
12. `Not imported` and preview texts show element names, `HostName`s and servers from the input (in the window only, never in logs).

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| `docs/03-backlog/tasks/p03-hardening-release/033-…md` §2 bullet 2 (Q2) | `` `-u/--user`, `-g/--authgroup` `` | ruling-dependent: `` `-u/--user`, `--authgroup`, `-g/--usergroup` (→ <ruled field>) `` (D2a) |
| same §2 bullet 1 (Q2) | ``auth group `UserGroup` (if any)`` | ruling-dependent (D2b) |
| same §6 AC4 (D14) | `` (e.g. `server: http:// not allowed`) `` | `` (e.g. `server_url: scheme is not https`) `` |
| same §8 Known limits | 1–2 | append this plan's Known limits 1–7, 9–12 |
| same §2 bullet 2 (Q1) | — | add: `` a candidate without a username takes the sheet's `Username for Profiles without one` `` |
| `crates/core/Cargo.toml` `description` | `…and the openconnect argument builder and output parser` | `…, the openconnect argument builder and output parser, and the Profile import parsers` |
| `crates/core/src/lib.rs` module doc | `…and the Settings window's view model ([`settings_model`] …)` | add `the Profile import parsers ([`import`])` |
| `crates/core/src/settings_model/mod.rs` module doc filter table | three rows | add row `sheet open | Import(_), Worker, Active | ignored`; busy row unchanged |
| `crates/core/src/profile/store.rs` module doc | `Each successful write saves the whole new list` | unchanged sentence; `add_many` doc states one save |
| `crates/agent/src/runtime/settings_worker.rs` module doc | job list ends at `Status: has_password` | add `ReadImport`: reads and parses, no store or Keychain call; `Import`: clash names, then 001 `add_many` (one save), no Keychain call |
| `crates/agent/src/ui/controller.rs` module doc | `…Quit drops the state without a prompt.` | add `SettingsEffect::ChooseFile` runs `Desktop::choose_xml_file` on the main thread |
| `crates/agent/src/platform/mod.rs` compile_error text | `(event_loop, …, MacDesktop, …)` | unchanged (MacDesktop already named) |
| `docs/01-technical-specs/07-coding-standards/app.md` | — | none: Layout's "parsers" already covers `import`; no rule changes |

## Step-by-Step Instructions

1. `Cargo.toml` `[workspace.dependencies]`: `quick-xml = { version = "0.41.0", default-features = false }`, `shell-words = "1.1.1"`; `crates/core/Cargo.toml` takes both; agent `objc2-app-kit` features `NSOpenPanel`, `NSSavePanel`, `NSPanel`, `NSWindow`; `objc2-foundation` `NSArray`.
2. Core `profile/store.rs`: `add_many` + `saves` counter; T40 in `crates/core/tests/profile_store.rs` (cap, clash, read-only, empty) and the in-module test for `fail_at` (needs `cfg(test)` access).
3. Core `import/mod.rs`, `check.rs`, `names.rs`: types, T35, T36 (in-module).
4. Core `import/xml.rs`: T01–T14 in `crates/core/tests/import_xml.rs` with fixtures under `crates/core/tests/fixtures/import/` (`three_hosts.xml`, `three_hosts_prefixed.xml`, `billion_laughs.xml`, `xxe_file.xml`, `dtd_url.xml`); generated shapes (sizes, counts, depth) built in the test.
5. Core `import/cmdline.rs`: T20–T32 in `crates/core/tests/import_cmdline.rs`.
6. Core `import/files.rs`: T45, T46 in `crates/core/tests/import_files.rs` (tempdirs; `find_cisco_in` takes the folders).
7. Core `settings_model/import.rs` + `mod.rs`/`text.rs` changes: T50–T59 in `crates/core/src/settings_model/import_tests.rs`.
8. Agent `runtime/settings_worker.rs`: `add_many` on `ProfileRepo`, `StoreRepo`, `UnavailableRepo`, fakes `TempRepo` (`tests/support/recording.rs`) and `KeepsListing`; `ReadImport`/`Import` arms; T60 in `tests/settings_worker.rs`, T61 in `tests/off_main_thread.rs` + `tests/settings_worker.rs`.
9. Agent `ui/controller.rs`: `Desktop::choose_xml_file`, `ChooseFile` effect; fakes in `tests/settings_flow.rs`, `tests/menu_flow.rs`; T62, T65–T67 in `tests/settings_flow.rs`.
10. Agent `platform/macos.rs`: `MacDesktop::choose_xml_file` (D8).
11. Agent `ui/settings_view.rs`: `Import…` button, sheet modal; T70, T71 (kittest, in-module).
12. Doc fixes above; claims scan; `make x CMD="…"` lint + fmt + clippy + the new/changed tests; `make security`.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G4 each list threat line, closed allow-list, default branch and the exact refusal (`ImportError` variant / ignored message); every §8b shape maps to T06–T10, T22, T24–T26 |
| 2 Kinds | pass | closed lists: XML events (D5), `OPTIONS` + `Kind`, `Item`, `Why`, `ImportError`, `ImportMsg`, `SheetStatus`, `ImportSource`; unlisted → refused/listed (G1, G2 default). Kinds named by the task/§8b present: `--passwd*`, `--cookie*`, `--token-secret`, `--script*` (`SECRET_PREFIXES` + table rows); `openconnect --help \| grep -E -- '--(passwd\|cookie\|token-secret\|script\|key-password\|mca-key-password\|form-entry)'` (9.21) → 11 options; the value-taking ones (`-F`, `-p`, `--token-secret`, `-C`, `-s`, `--mca-key-password`) are `Secret` rows, the no-value ones (`--passwd-on-stdin`, `--cookie-on-stdin`, `--cookieonly`, `-S`, `--key-password-from-fsid`) are listed by name with nothing to read |
| 3 Locks | N/A | no lock; one worker thread orders the store's writers (011) |
| 4 Tests | pass | every AC (T01, T20, T22, T05/T30, T52–T53/T36/T40, T06–T09), §8 (T23, T03, T04, T54, KL), §8b (T06–T10, T22, T24–T26), §9b (T57, T65, T01 defaults), §13 lines 1–7 (T01, T20–T21, T22, T05/T30, T52/T53/T65, T06–T10/T24–T26/T66, T61/T62) have rows; siblings → T56, T57, T60, T65 |
| 5 Known limits | pass | 12 limits listed; each unverified constant (9.21 table, Q2 behaviour) is a limit and a Doc-fix row for §8 |
| 6 Siblings | pass | `grep -rn "fn add_many\|fn duplicate\|set_profiles(" crates/` and a read of `profile/store.rs` → the store's writers `add`/`update`/`delete`/`duplicate` (all through `commit`), their only caller the Settings worker (+ the test fake `TempRepo`), the menu's `set_profiles` (`ui_model`, called from `on_settings_done`); each a _Siblings_ row |
| 7 Doc fixes | pass | `grep -rn -i "authgroup\|UserGroup" docs/` → the task doc only (D2a/b); `grep -rln "server: http" docs/` → the task doc's AC4 (D14); `grep -n "description" crates/core/Cargo.toml`; module docs of `lib.rs`, `settings_model/mod.rs`, `settings_worker.rs`, `controller.rs` → rows above |
| 8 Outbound order | N/A | no outbound call |
| 9 Stale text | pass | Q1–Q3 are flagged as questions for the ruling, not left open in the build: _Built_ says what is built either way; no other round or language idiom |
