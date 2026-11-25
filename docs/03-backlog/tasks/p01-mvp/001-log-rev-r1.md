verdict: FAIL
mode: normal
pass_sha: a4ae9d7157ca7a0357cdaee7a136fea023fc7abd
run: quick

# 001 — code review, round 1

Full gate not run, by policy; scoped to the diff. Run level quick: preflight, test-related: run
level quick (no test run by the reviewer; the implementer's _Commands run_ row at 58238c6 —
fmt, clippy `-D warnings`, `--no-default-features` check, nextest 81 passed incl. GUI T65/T66 —
is the test evidence; HEAD a4ae9d7 differs from 58238c6 only in `001-log-imp-r1.md` and
`001-log-plan.md`). Probes ran from a scratch crate outside the repo (deleted afterwards).

## 4.0 reuse check (app)

reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:

(security_sensitive: no reuse in any case.)

## New tests / 4.2

- New and changed tests: not rerun (quick); the implementer's run at 58238c6 is the evidence.
- 4.2 `test-related`: not run (quick).
- `make security` on the branch: gitleaks no leaks; cargo audit; cargo deny `advisories ok, bans ok, licenses ok, sources ok`; osv-scanner no issues; `security: all scanners passed`.

## Findings (ranked)

### F1 — T33 does not run the §8b field shapes through the file load path it claims (check a2 / b)

- `crates/core/src/profile/codec_tests.rs` `hostile_field_values_in_file_are_refused` has 13 rows.
  The plan's T33 row (status `pass`) says "each T02/T03/T05/T07/T09 shape written into a file →
  `Invalid{line of the value, field}`". The general.md checklist (_Hostile shapes_) asks for every
  §8b shape "at the unit level and through the full app". These §8b shapes are never decoded from a
  file in any test: `file:///etc/passwd`, `javascript:…`, `h?x=1`, `h#f`, `" h"`, `"h "`, `-h`,
  `https://:443`, `https://[::1`, a NUL in `server_url`, `\r` / ESC / C1 in the text fields,
  URL-safe / unpadded / 45-char fingerprints, and `protocol = ""`. The unit tests on the
  constructors (T02, T03, T05, T07, T09) and 13 file rows do not make the row's "each" true.
- Code is right: probe P-R30 decoded each missing shape from a file. All were refused with
  `Invalid{line, Some(id), field, reason}` and the expected reason (table below), so this is a
  test-only gap.
- Fixed: T33 iterates the same row tables as T02/T03/T05/T07/T09 (shared `const` tables, or a
  loop over every refused-shape row there), writes each into a file and asserts
  `Invalid{line of the value, Some(id), field, reason}` plus `assert_no_values`. The other option
  is to narrow the plan row to the shapes built and justify the rest by construction, but the
  checklist line asks for the full-app layer, so building the test is the expected fix.
- Class: a test table row that claims "each shape" but builds a subset.

| shape (decoded from a file, probe P-R30)                            | result                                                        |
| ------------------------------------------------------------------- | ------------------------------------------------------------- |
| `server_url = "file:///etc/passwd"`                                 | refused `Scheme` line 6 — no test row                         |
| `server_url = "javascript:alert(1)"`                                | refused `BadPort` — no test row                               |
| `server_url = "h?x=1"` / `"h#f"`                                    | `Query` / `Fragment` — no test row                            |
| `server_url = " h"` / `"h "` / `"-h"`                               | `Whitespace` / `Whitespace` / `LeadingDash` — no test row     |
| `server_url = "https://:443"` / `"https://[::1"` / `"h\u0000"`      | `EmptyHost` / `UnclosedBracket` / `ControlChar` — no test row |
| `name = "a\rb"`, `username = "a\u001bb"`, `auth_group = "a\u009fb"` | `ControlChar` — no test row                                   |
| fingerprint `…-=` (URL-safe), 44 chars without `=`                  | `BadFormat` — no test row                                     |
| `protocol = ""`                                                     | `NotInList` — no test row                                     |

## Probes (all new; the impl log has no reviewer-side probe table)

| #     | probe                                                                                                                           | result                                                                                                |
| ----- | ------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| P-R1  | URL `https://h:443:443`, `[::1]:0`, `https:///h`, `//h`, `https:/h`, `https:h`                                                  | `BadHost`, `BadPort`, `EmptyHost`, `EmptyHost`, `BadPort`, `BadPort`                                  |
| P-R2  | URL scheme case `HTTP://h` / `Https://h`                                                                                        | `Scheme` / `https://h`                                                                                |
| P-R3  | URL `h/x://y` inside path (`https://h/x://y`)                                                                                   | `BadPath` (split on first `://` gives a scheme with `/`)                                              |
| P-R4  | Unicode host look-alikes: fullwidth colon `ｈ：443`, `h。example`, ZWSP, soft hyphen, BOM, U+202E                               | `BadHost`; `https://h.example` ×4 (UTS 46 maps/ignores); `BadHost`                                    |
| P-R5  | Fullwidth IPv4 `１.２.３.４`, `1.2.3.4.5`, `0x7f000001`, `0.0.0.0`, `[::]`, `[::ffff:1.2.3.4]`                                  | `https://1.2.3.4`; `BadHost`; accepted ×4 (shape only, KL2)                                           |
| P-R6  | Port `h:00443`, `h:000443`, `h:١` (Arabic digit)                                                                                | `https://h:443`; `BadPort`; `BadPort`                                                                 |
| P-R7  | Path `h/%00`, `h/%0a`, `h/../../etc`, `h/%2e%2e/`, `h//x`                                                                       | accepted as stored (allow-list `%XX`; stays encoded, one argv element)                                |
| P-R8  | Host `h_x`, `h*`, `%68.example`, `a..b`, `.h`, `h\`, 9-group v6                                                                 | `BadHost` ×7                                                                                          |
| P-R9  | IDN `BÜCHER.example`, `XN--BCHER-KVA.example`, emoji, `ß`, combining mark                                                       | lowercase punycode ×5                                                                                 |
| P-R10 | Username `U+2028 x`, `x U+202E y`, `" "`, `U+FEFF -x`, NBSP `-x`, fullwidth `－x`, `‐x`                                         | all accepted (Cc-only rule, KL4; not ASCII `-`, so no flag shape)                                     |
| P-R11 | TOML integer `1_0`, `0xA`, `-0`, `1e1`, `schema_version = 0_1`                                                                  | 10; 10; `OutOfRange`; `WrongType`; `Syntax`                                                           |
| P-R12 | Duplicate key via `"name"` and `'name'`; dotted `name.x`                                                                        | `Syntax{7}` ×3                                                                                        |
| P-R13 | Dotted unknown `extra.password`, nested `[[profile.sub]]`, top `[password]`                                                     | `UnknownKey` `extra` / `sub` / `password`                                                             |
| P-R14 | Inline-table `profile = [{…}]`; same with `password`                                                                            | accepted; `UnknownKey{2, password}`                                                                   |
| P-R15 | `id = 1979-05-27`; multi-line name with `\n`; `"\u0085"` escape                                                                 | `WrongType{id}`; `ControlChar`; `ControlChar`                                                         |
| P-R16 | `schema_version` inside `[[profile]]` only; `[profile]` then `[[profile]]`; `profile = [[]]`; empty `[[profile]]`               | `MissingSchemaVersion`; `Syntax`; `WrongType{profile}`; `MissingField{id}`                            |
| P-R17 | BOM at file start; CRLF line ends                                                                                               | load OK ×2                                                                                            |
| P-R18 | Unknown key `jsmith` / 32×`a`                                                                                                   | key kept (rule `[A-Za-z0-9_-]{1,32}`; see note N2)                                                    |
| P-R19 | `schema_version = "https://markerhost"`                                                                                         | `WrongType{1, schema_version}`, no value                                                              |
| P-R20 | encode → decode of name `a'b"c\d '''""" U+FEFF U+2028`, username `u#x = 1`, auth group `[[profile]]`                            | TOML escapes them; round trip equal                                                                   |
| P-R21 | add `Work ` (trailing space) after `Work`; `WORK`; `İ` then `i̇`                                                                 | accepted; `NotUnique`; `NotUnique`                                                                    |
| P-R22 | duplicate of a duplicate                                                                                                        | `Work copy copy`                                                                                      |
| P-R23 | `profiles.toml` a symlink to a file elsewhere: open, then add                                                                   | loads through link; save replaces the link with a regular file; target bytes unchanged                |
| P-R24 | temp path planted as a directory, then add                                                                                      | `Io(PermissionDenied)`, list unchanged                                                                |
| P-R25 | file deleted while Writable, `reload()`                                                                                         | Ok, zero Profiles (missing file = empty, per AC)                                                      |
| P-R26 | existing `profiles.toml` 0644, then a save                                                                                      | 0600 after save                                                                                       |
| P-R27 | state matrix ReadOnly × {unreadable 000, not UTF-8, missing schema, 101 Profiles, directory} × {add, update, delete, duplicate} | `ReadOnly` ×20; `list()` empty; `get()` None; file metadata unchanged; no temp file; reload stays Err |
| P-R28 | state matrix Writable =100: add / duplicate / duplicate(missing) / update / delete; then duplicate at 99                        | `TooManyProfiles` / `TooManyProfiles` / `NotFound` / Ok / Ok; Ok → 100                                |
| P-R29 | Other spawns of the agent binary in tests (`ping_helper_cli.rs`) reaching the profile path under the real HOME                  | none: every case exits 2 at clap or takes `--ping-helper` before `open_at_startup`                    |
| P-R30 | §8b shapes not in T33, decoded from a file                                                                                      | all refused with the expected field and reason (F1 table)                                             |

State matrix (security_sensitive): every cell of the plan's matrix was checked. P-R27 and P-R28
probed the ReadOnly and =100 rows live. The Writable <100 row comes from P-R21, P-R22 and P-R24
plus T40–T45 and T54–T55 (implementer evidence). Concurrency: N/A, writes take `&mut self` (in
one process); multi-process is KL1.

## Checks

- a (ACs): each AC has a named test with matching assertions (read). F1 is the only gap. FR-PROF-001 (model part) and FR-PROF-002 (full) are delivered.
- a2 (Test table): sources listed independently (§6 ×13, §8, §8b, §9b, §13, fr_refs). Only difference: T33 (F1).
- b (§13): every line has tests or a holding N/A. The security_sensitive matrix has ≥ 10 probes (P1–P14 plus P-R1–P-R30).
- c (§3 out of scope): no UI, Keychain, argv builder or IPC change (`crates/core/src/ipc` untouched).
- d (invariants): Validate at the boundary holds (typed, size-limited, unknown keys refused, P-R11–P-R19). No personal data in logs holds (T12, T30, T64, T65, P-R19). VPN credentials only in the Keychain: no secret field exists, and `password` is refused (T22). Helper command set: not touched.
- e (provisioning): `ensure_private_dir` checks `symlink_metadata` before creating. The store removes and then `O_EXCL`-creates the temp file.
- f (spec match): Profile, Server fingerprint, the `profiles.toml` path, the 7 protocols and the limits all match the task and spec.
- g (standards): clippy and fmt are clean (impl evidence). Each `#[allow]` carries a reason. There is no `unwrap`/`expect` outside tests. New dependencies come from `[workspace.dependencies]`.
- h (security / data loss): `make security` clean. Desktop baseline: no secret in argv, env, files or logs; no `unsafe`; start-up I/O runs before the event loop. Supply chain: `uuid` and `idna` are licensed per `deny.toml` and pinned in the lock file.
- i (docs/claims): app.md DF3 and architecture.md DF4 are true to the code. Claims-scan gives 88 lines, all in task-doc or log files; the code docstrings are cleared per the impl log's `line | cleared by` table (re-checked: the `server_url.rs` grammar text, the codec "no value" line and the store ReadOnly line hold, P-R1–P-R27).
- k: no guard bypassed. Every probe of G1–G9 was refused by the default branch or accepted within the stated allow-list.

## Notes (non-blocking)

- N1 accept: `crates/agent/src/profiles.rs` calls `std::fs` and `std::os::unix` (`ensure_private_dir`) outside `platform/`. Three texts disagree: architecture.md "Only `platform/` modules touch the OS", task §2 ("Agent platform module … creates it"), and §4c ("Platform code: only the Application Support path lookup"). The plan chose `profiles.rs` and the plan review accepted it. If 011 adds more directory I/O, consider moving it behind `platform/`.
- N2 accept (flag: personal-data edge): `UnknownKey` keeps a short key such as `jsmith` (P-R18). The AC allows this; it was already noted at plan review.
- N3 accept: `server_url` paths accept `%00` / `%0a` (P-R7). They stay percent-encoded in one argv element. 005 (argument builder) should keep passing the URL as a single argument.
- N4 accept: names that differ only by trailing whitespace (`Work` / `Work `) and whitespace-only usernames are accepted (P-R10, P-R21). The AC is silent; 011 (Settings UI) may trim.
- N5 accept: a directory planted at `.profiles.toml.tmp` blocks every save with `Io` until removed (P-R24). Only the same user can plant one, and nothing is lost.
- N6 accept: architecture.md's module map changed (DF4) without an ADR, although the file says "change it only with an ADR". The edit records a task-named module path and fails the ADR bar (not hard to reverse). It was accepted at plan review.

## Commands run

| command                                                                                                                                                                                                                            | exit                                 |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------ |
| `git fetch origin`                                                                                                                                                                                                                 | 0                                    |
| `git diff --stat origin/dev...HEAD`; `git diff origin/dev...HEAD -- crates/agent Cargo.toml crates/core/Cargo.toml crates/core/src/lib.rs crates/core/tests/boundaries.rs docs/01-technical-specs`; `git diff --stat 58238c6 HEAD` | 0                                    |
| `node scripts/test-evidence.mjs check --app app --task-doc docs/03-backlog/tasks/p01-mvp/001-profile-model-and-profiles-toml-store.md`                                                                                             | 1 (reuse: no)                        |
| `make tools-up`                                                                                                                                                                                                                    | 0                                    |
| `make security`                                                                                                                                                                                                                    | 0 (`security: all scanners passed`)  |
| `node scripts/claims-scan.mjs`                                                                                                                                                                                                     | 0 (88 lines, all task-doc/log files) |
| probe crate `/tmp/rev001probe` (path dep on `crates/core`): `cargo +1.100.0 run -q`, three probe programs (P-R1–P-R30)                                                                                                             | 0                                    |
