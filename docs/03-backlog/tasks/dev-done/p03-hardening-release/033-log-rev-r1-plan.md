verdict: FAIL
mode: plan
pass_sha: f51fe04

# 033 — plan review, round 1

Scope: task doc, `033-log-plan.md` (f51fe04), spec §F17/§F2 (interface spec v1), FR-IMP-001,
general.md _Claims and guards_ / _Guards_, app.md (header and _Dependencies_) for D4, decisions
README. No source, no tests, no make target (plan mode; run: quick). Full gate not run, by policy.
The only host command was `openconnect --help` / `man openconnect` (9.21), run to check the facts
behind Q2/Q3.

## Rulings

| #                     | Ruling                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Does the plan's _Built_ option stand?       |
| --------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------- |
| Q1 username           | **Accepted as built.** Field-by-field `check_candidate` with 001's own types (username skipped only when the source gave none) at Read, one shared `Username for Profiles without one` field, `Import` enabled only when every checked candidate has a valid username, and the full `ProfileFields::parse` inside the new `ProfileStore::add_many` at Import (one save, all or nothing). This keeps AC1 (3 entries → 3 candidates) and AC4 (001 is the authoritative check), and T35 keeps `check_candidate` equal to 001. It needs the §2 doc fix in F4.                                                                                                                                                                                    | Yes                                         |
| Q2 `-g` / `UserGroup` | **Use the proposed alternative.** `openconnect --help` (9.21): `-g, --usergroup=GROUP  Set path of initial request URL`; `man openconnect`: "`openconnect --usergroup=loginPath vpn.server.com` and `openconnect https://vpn.server.com/loginPath` are equivalent"; `--authgroup` ("Select GROUP from authentication dropdown") has no short form. Cisco's `HostEntry/UserGroup` is the group-URL path in the same sense. The task doc's `-g/--authgroup` merges two different options, so building it as written would make imported Profiles that don't match the command line they came from. Mapping: `--authgroup X` → `auth_group`; `-g X` / `--usergroup X` / XML `UserGroup X` → server URL path `/X`, checked by 001's `ServerUrl`. | **No.** See F1.                             |
| Q3 `--server`         | **Count `--server=SERVER` / `--server SERVER` as the server.** The man page names it as the same thing as the positional argument ("As an alternative, define the VPN server as non-option command line argument"). Its value goes through the same 001 `ServerUrl` check, so the allow-list gets no new field. `--server` plus a positional, or two `--server`s → `more than one server`.                                                                                                                                                                                                                                                                                                                                                   | **No.** See F2.                             |
| D4 no ADR             | **Accepted: no ADR.** app.md _Dependencies_ (line 181) is the specific rule for crates: a reason in the PR plus `cargo deny`. The decisions README's three conditions don't hold for a parser crate behind one module. Precedent: `exacl` and `idna` are in `Cargo.lock` without an ADR (`decisions/` holds 0001–0005 only). `quick-xml 0.41.0` is already in `Cargo.lock`. Both crates are named in task §10.                                                                                                                                                                                                                                                                                                                               | Yes (non-blocking note N1 on app.md line 5) |

## Findings (most severe first)

### F1 — Q2 built as the task doc says maps `-g`/`UserGroup` to the wrong field (plan: Q2 row, G1, G2, T01, T03, T05, T20, KL10)

- What: the plan builds `-g`/`--usergroup` and XML `UserGroup` → `auth_group`. openconnect 9.21 defines them as the URL path (see the Q2 ruling). The imported Profile then sends a login-form group where the user's setup sends a path, so FR-IMP-001's "import Profiles" doesn't hold (QA §11 "the previews match" fails for a group-URL setup).
- Fixed looks like: the plan builds the alternative and states one rule for both parsers. The server has no path → append `/X`. The server already has a path → keep the server's own path and list `UserGroup` / `Flag(--usergroup)` as not imported (`Why` e.g. `ServerHasPath`). Say whether a leading `/` in X is stripped. X that 001's path grammar refuses (space, `?`, `#`, `..`) → `Invalid(server_url, …)`.
- Test rows to change: T01 (entries carry `UserGroup` → server path, `auth_group` None); T03 (HostAddress with path + `UserGroup` → own path kept, `UserGroup` listed); T05 (drop "129-char UserGroup → auth_group TooLong"; add a `UserGroup` with a space → `(server_url, …)`); T20 (`-g Staff`, `-gStaff`, `--usergroup=Staff`, `--usergroup Staff` → `https://vpn.example.com/Staff`; `--authgroup=Staff` → `auth_group`; `-g Staff https://vpn.example.com/x` → path `/x` kept, `--usergroup` listed). Update G1/G2 invariant text and KL10.
- Class: an import field mapping must follow openconnect's own meaning of each option.
- Sibling table (shapes the plan must place):

| shape                                          | plan result today          |
| ---------------------------------------------- | -------------------------- |
| `-g Staff vpn.example.com`                     | auth_group = Staff (wrong) |
| `--usergroup=Staff vpn.example.com`            | auth_group (wrong)         |
| `-gStaff` cluster form                         | unspecified                |
| XML `UserGroup` + `HostAddress` without a path | auth_group (wrong)         |
| XML `UserGroup` + `HostAddress` with a path    | unspecified                |
| `--authgroup Staff`                            | auth_group (correct)       |

### F2 — Q3: `--server` not counted as the server (plan: Q3 row, T23, KL11, G2 allow-list)

- What: with the ruling, `openconnect --server=vpn.example.com` must give a candidate. The plan refuses it `no server`.
- Fixed looks like: in `OPTIONS`, `--server` has `Kind::Server` (takes a value) and is counted with the positionals. T23 changes: `--server=a.example` → candidate; `--server a.example` → candidate; `--server=a.example b.example` → `MoreThanOneServer`; `--server a --server b` → `MoreThanOneServer`; `--server=-x` → `Invalid(server_url, LeadingDash)`. Drop KL11. Add `--server` to G2's allow-list.
- Class: the closed list names the server field, not the syntax for it.
- Sibling table:

| shape                   | plan result today                                 |
| ----------------------- | ------------------------------------------------- |
| `--server=a.example`    | `NoServer` + listed                               |
| `--server a.example`    | value consumed, `NoServer`                        |
| `--server=a b`          | `NoServer` + listed (should be MoreThanOneServer) |
| `--server a --server b` | unspecified                                       |
| `--server=-x`           | unspecified                                       |

### F3 — Command-line kinds the plan doesn't classify (checklist items 2 and 4; Self-review items 2 and 4 marked these pass)

- What: G2's classification has no stated outcome and no test row for these kinds:
  (a) **A mapped option given twice** (`-u a -u b`, `--protocol gp --protocol nc`, two `--servercert`, `--authgroup a --authgroup b`, `-g a --usergroup b`). XML has `RepeatedElement` (T11); the command line has nothing.
  (b) **Tokens before `openconnect` other than `sudo`**: an environment assignment (`PASS=PLANTED-SECRET-033 openconnect --passwd-on-stdin vpn.example.com`), a pipe (`echo PLANTED-SECRET-033 | sudo openconnect --passwd-on-stdin vpn.example.com`), a here-string (`openconnect vpn.example.com <<< PLANTED-SECRET-033`), a redirect (`< pwfile`). Users paste exactly these lines, and each carries a secret in a position the secret-flag table never sees. The count rule probably refuses most of them, but the plan neither states it nor tests it. `PASS=x openconnect --passwd-on-stdin` (one positional, no server) becomes a candidate whose server is the secret-bearing token; it is listed under `Invalid(server_url, …)` with `Item::CommandLine`, and no row asserts that the token isn't shown.
  (c) The Threat & Probe Matrix lists `|` and `&&` against T24, but T24's assertion has only `$(…)`, backticks and `;`.
- Fixed looks like: (a) one stated rule (refuse the candidate `repeated option <name>`, or last-wins like getopt, then list the earlier ones by name) and a row T33. (b) A stated outcome per prefix kind and a row T34 with the four lines above: `PLANTED-SECRET-033` appears in no report `Debug`/`Display`, no `ImportView` string and no `capture_logs()` text, and each is refused (`MoreThanOneServer`) or listed without its value. (c) T24 asserts `vpn.example.com | tee x` and `a && openconnect b` → `MoreThanOneServer`.
- Class: every token kind in a pasted line has a stated outcome (rule 5: the default refuses).
- Sibling table: the nine shapes in (a)–(c) above, each `unspecified` in the plan.

### F4 — [wording] Task doc fixes for the rulings and the plan's new behaviour (checklist item 7)

The plan's _Doc fixes_ rows for §2 are "ruling-dependent", and the §8 row says "append this plan's Known limits" without the text. Here is the exact text. File: `docs/03-backlog/tasks/p03-hardening-release/033-import-profiles-from-anyconnect-xml-and-openconnect-command-lines.md`.

1. Line 32, old: ``    server `HostAddress`, auth group `UserGroup` (if any), protocol `anyconnect`; everything``
   new: ``    server `HostAddress` with `UserGroup` (if any) as its URL path (openconnect's `--usergroup`; a `HostAddress` that already has a path keeps it and `UserGroup` is listed as not imported), protocol `anyconnect`; everything``
2. Lines 37–38, old: ``    `-u/--user`, `-g/--authgroup`, `--servercert` (a `pin-sha256:` value), `--reconnect-timeout`,`` / `    the one positional server; every other flag → skipped with its name (values of`
   new: ``    `-u/--user`, `--authgroup` (→ auth group), `-g/--usergroup` (→ the server's URL path, as openconnect does; a server that already has a path keeps it and `--usergroup` is listed as not imported), `--servercert` (a `pin-sha256:` value), `--reconnect-timeout`,`` / ``    the one server (positional or `--server`); every other flag → skipped with its name (values of``
3. After line 40 (`    ≤ 4 KiB input.`) insert:
   ``  - A candidate without a username (every AnyConnect entry; a command line without `-u`) is checked field by field with 001's types except `username`; the sheet's `Username for Profiles without one` field fills it, `Import` is enabled only when every checked candidate has a valid username, and `Import` runs 001's full validation through `ProfileStore::add_many` (one save, all or nothing).``
4. Line 78, old: ``  the field (e.g. `server: http:// not allowed`) (FR-IMP-001).`` new: ``  the field (e.g. `server_url: scheme is not https`) (FR-IMP-001).``
5. After line 93 (Known limit 2) insert:

```
  3. One command per paste; tokens before `openconnect` other than `sudo` (environment
     assignments, `sudo`'s own options, a pipe) are not recognised and count as servers, so the
     line is refused `more than one server` (or as the outcome F3 rules).
  4. Abbreviated long options (`--prot=gp`) are not recognised; an option not in openconnect
     9.21's `--help` list is listed by name and assumed to take a value, so
     `--unknown vpn.example.com` is refused `no server`.
  5. XML: UTF-8 only; a DTD, a processing instruction, or an entity other than `lt gt amp apos
     quot` and character references refuses the whole file; element depth ≤ 32.
  6. The paste box and the read job's text are zeroized; the split tokens and egui's input
     events are not.
  7. The file picker blocks the menu-bar event loop while it is open.
  8. `Find AnyConnect profiles` reads at most 32 `.xml` regular files per folder (no symlinks,
     no subfolders); at most 100 candidates per read; `Not imported` shows at most 200 rows;
     shown names are cut to 64 characters.
  9. `--servercert` values other than `pin-sha256:` are not imported.
  10. A command-line candidate is named after its server's `host[:port]` (cut to 64 chars); an
      entry identical to an earlier one is listed as not imported (`same as an earlier entry`).
  11. The preview and `Not imported` show names and servers from the input, in the window only,
      never in logs.
```

(If F3(a) rules refusal or last-wins for repeated options, add it as limit 12 in the same words as the plan.)

### F5 — [wording] Stale text in the plan (checklist item 9)

- `033-log-plan.md` T50: old `…prompt open, dirty-free not required` → new `…prompt open`.
- Q2 row: old `(openconnect's own \`--xmlconfig\` reader appends it to the host address, as far as I know; unverified)`→ new`(\`man openconnect\` 9.21: \`--usergroup=loginPath vpn.server.com\` equals \`https://vpn.server.com/loginPath\`)`.
- Q1–Q3 rows and KL10/KL11: once the plan fix lands, replace "needs a ruling … if the ruling confirms" with the rulings above (Q1 built; Q2 alternative; Q3 `--server` counted).

## Checklist (plan review)

| item                              | result                                                                                                                                                                                                                                         |
| --------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1 Threat model and refusal shapes | pass: G1–G4 each have an invariant, a threat line, a closed allow-list, a refusing default, an unknown-construct test (`<T33Probe>`, `--t28-probe`, `-Ü`) and the exact `ImportError`/`Why`; every §8b shape is mapped (T06–T10, T22, T24–T26) |
| 2 Kinds                           | FAIL: F3 (repeated mapped options, prefix tokens); F1/F2 (usergroup and `--server` kinds wrongly placed)                                                                                                                                       |
| 3 Locks                           | N/A: no lock; one `settings-worker` thread orders the store's writes (011)                                                                                                                                                                     |
| 4 AC → test row                   | FAIL: F3(c) (a matrix row whose test doesn't assert it); other ACs, §8, §8b, §9b and §13 lines map to rows                                                                                                                                     |
| 5 Known limits                    | pass in the plan; carried to the task doc by F4.5                                                                                                                                                                                              |
| 6 Siblings                        | pass: store writers, reload, menu refresh, Keychain retry list, later fields                                                                                                                                                                   |
| 7 Doc fixes                       | FAIL as wording: F4                                                                                                                                                                                                                            |
| 8 Outbound order                  | N/A: no outbound call or job                                                                                                                                                                                                                   |
| 9 Known traps                     | FAIL as wording: F5                                                                                                                                                                                                                            |

## Notes (non-blocking)

- N1 _defer_ (human / keel doc owner): app.md line 5 says "a new library or pattern needs an ADR", which conflicts with app.md _Dependencies_ (line 181) and the decisions README. Proposed rewording, outside this task's scope: "a new framework or architectural pattern needs an ADR; a new crate follows _Dependencies_".
- N2 _accept_: D11 keeps split tokens as plain `String`s (Known limit 6). Secret: they are dropped at the end of the parse and appear in no `Debug`.
- N3 _accept_: D8 `setAllowedFileTypes` deprecated (`#[allow(deprecated)]` with a reason). The filter is UX only; the parser limits are the guard.

## Commands run

| command                                                                                                | exit |
| ------------------------------------------------------------------------------------------------------ | ---- |
| `git fetch origin`                                                                                     | 0    |
| `git log --oneline -3`; `git log --oneline origin/dev -1`; `git rev-list --count HEAD..origin/dev` (0) | 0    |
| `grep` over task doc, requirements.md, interface spec, app.md, decisions/, Cargo.lock                  | 0    |
| `openconnect --help`, `openconnect --version` (v9.21), `man openconnect` (usergroup/authgroup/server)  | 0    |
| `git status --short`                                                                                   | 0    |
