verdict: FAIL
mode: plan
pass_sha: e8b54b507a587f20468cd96f82a04486c0231ac8

# 001 — plan review, round 1

Scope: task doc, `001-log-plan.md` (e8b54b5), spec_refs summaries, architecture.md, app.md
(Config/data), general.md _Claims and guards_ / _Guards_ / _Test checklist_, deny.toml, and the
doc-fix target lines (old text checked verbatim). No code, tests, make targets or probes (plan mode).
All findings are `[wording]`: the design holds; the task doc / plan text must be brought in line.

## Rulings on D1–D8 and DF1–DF8

| item                                          | ruling                                                                        |
| --------------------------------------------- | ----------------------------------------------------------------------------- |
| D1 flat option keys                           | accepted; needs a §2 clarification (F1 row e)                                 |
| D2 DeTable walk, no serde on load             | accepted (value-free errors are the reason; serde/toml messages carry values) |
| D3 absent `protocol` → anyconnect             | accepted                                                                      |
| D4 `auth_group = ""` refused                  | accepted, but contradicts AC 5 literally ("≤ 128 chars" admits 0) → F1 row b  |
| D5 `ocui_core::profile`                       | accepted with DF4                                                             |
| D6 `$HOME`, no `directories`                  | accepted with DF3                                                             |
| D7 chmod existing dir to 0700, refuse symlink | accepted; new behaviour not in §2 → F1 row d                                  |
| D8 open + log at start-up                     | accepted                                                                      |
| DF1, DF3–DF7                                  | old text verified verbatim at the cited lines; new text accepted              |
| DF2                                           | accepted (references plan KL4–9 verbatim)                                     |
| DF8                                           | no-op row; fine                                                               |

## Checklist

| #   | item                            | result                                                                                                                                                             |
| --- | ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1   | Threat model and refusal shapes | pass — G1–G10 each have invariant, threat line, allow-list, refusing default and test-defined unknown construct; all by construction or parsed                     |
| 2   | Kinds                           | fail (wording) — F2: TOML integer literal kinds (radix forms, i64 overflow) for `schema_version` / `reconnect_timeout_secs` have no stated outcome; P3 asserts one |
| 3   | Locks                           | N/A — no lock; `&mut self` writes, multi-process is KL1                                                                                                            |
| 4   | AC → test rows                  | pass — every AC, §8 bullet, §8b group, §9b line and §13 line has a row (checked independently)                                                                     |
| 5   | Known limits                    | pass — KL1–KL9, DF2 copies into §8                                                                                                                                 |
| 6   | Siblings                        | pass — file writers, external editor, second Agent, Keychain-on-delete, ipc; value entry points (decode/add/update/duplicate) all go through G1 by construction    |
| 7   | Doc fixes exact and complete    | fail (wording) — F1: five rulings/behaviours change what task-doc text says, no DF row. Self-review item 7 marked pass.                                            |
| 8   | Outbound order                  | N/A — no outbound call; refusal-before-write is T55                                                                                                                |
| 9   | Stale text                      | pass                                                                                                                                                               |

## Findings (ranked)

### F1 [wording] Doc fixes missing for five plan rulings (checklist item 7; self-review item 7 said pass)

The plan changes or narrows behaviour the task doc states, with no _Doc fixes_ row. Add these rows
(file `docs/03-backlog/tasks/p01-mvp/001-profile-model-and-profiles-toml-store.md`):

| row | site                                            | old → new                                                                                                                                                                                                                                                                                                                                                                                                                      |
| --- | ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| a   | §6 AC "A file that can't be read" (line 97–100) | `load returns a typed error naming the line and field (no field values)` → `load returns a typed error with no field values: the line and field for a key or value error (\`UnknownKey\` names the key only when it is 1–32 chars of \`[A-Za-z0-9_-]\`), the line for a TOML syntax error, and the kind alone for a file over 1 MiB, not a regular file, not readable, a missing \`schema_version\` or more than 100 Profiles` |
| a'  | §13 line 194                                    | `then the error names line and field without values` → `then the error names the line (and the field or key where there is one) without values`                                                                                                                                                                                                                                                                                |
| b   | §6 AC line 86                                   | `` `auth_group` absent or ≤ 128 chars; `` → `` `auth_group` absent or 1–128 chars (an empty string is refused; "no auth group" is the absent key); ``                                                                                                                                                                                                                                                                          |
| c   | §6 AC line 89–90                                | `followed by exactly 44 standard base64 characters ending in \`=\``→`followed by exactly 44 standard base64 characters ending in \`=\` that are the canonical encoding of 32 bytes (the 43rd character's 6-bit value is a multiple of 4)`                                                                                                                                                                                      |
| d   | §2 line 38                                      | `creates it with mode 0700 if missing, and opens the store.` → `creates it with mode 0700 if missing, sets an existing one to 0700, refuses a symlink or non-directory there, and opens the store.`                                                                                                                                                                                                                            |
| e   | §2 line 32–34, after the field list             | (append) ``All are keys of the `[[profile]]` table (no `options` sub-table).``                                                                                                                                                                                                                                                                                                                                                 |
| f   | §6, after the `ReadOnly` AC                     | (new bullet) ``- While read-only, `list()` is empty and `get()` returns none (FR-PROF-002).``                                                                                                                                                                                                                                                                                                                                  |
| g   | §9b line 155–156                                | ``new crates (`uuid`; `toml` already present) must pass `make security` (licence MIT/Apache).`` → ``new crates (`uuid`, `idna` with its ICU crates; `toml` already present) must pass `make security` (licences on the `deny.toml` allow-list: MIT/Apache, Unicode-3.0).``                                                                                                                                                     |

Sibling table (sites a ruling changes vs DF coverage):

| shape                                | result              |
| ------------------------------------ | ------------------- |
| D2 serde → DeTable (AC 1)            | covered, DF1        |
| D2 errors without field (AC 11, §13) | missing → row a, a' |
| D4 empty auth_group (AC 5)           | missing → row b     |
| canonical fingerprint (AC 6)         | missing → row c     |
| D7 chmod / symlink refusal (§2)      | missing → row d     |
| D1 flat keys (§2)                    | missing → row e     |
| read-only list empty (state matrix)  | missing → row f     |
| `idna` new crate (§9b)               | missing → row g     |
| D6 `directories` (app.md)            | covered, DF3        |
| D5 module path (architecture.md)     | covered, DF4        |

### F2 [wording] Integer-literal kinds have no stated outcome (checklist item 2)

`001-log-plan.md` _Codec walk_ says only "`reconnect_timeout_secs` integer else `WrongType`"; P3
expects `0x1` accepted and `99999999999999999999` → `Invalid{OutOfRange}`, which depends on how the
walker converts the parsed integer (toml may refuse the overflow at parse → `Syntax`). Append to the
_Codec walk_ paragraph, after `` `MissingField`; ``:
``integers: every TOML integer form (decimal with `_`/sign, `0x`, `0o`, `0b`) is converted to i64; a literal that does not fit i64 gives `Invalid{reconnect_timeout_secs, OutOfRange}` / `UnsupportedSchemaVersion{line}` when the walker sees it, or `Syntax{line}` if toml refuses it at parse (T23 asserts the variant the parser yields and that the digits never appear in Display/Debug);``
and add those rows (`0x1`, `0o12`, `0b1010`, `1_0`, `+10`, overflow) to T21/T23.

| shape                       | result                               |
| --------------------------- | ------------------------------------ |
| `0x1` schema_version        | asserted in P3, unspecified in walk  |
| `0o`/`0b` radix             | unlisted                             |
| `1_0`, `+10`                | unlisted                             |
| i64 overflow timeout        | P3 expectation may contradict parser |
| i64 overflow schema_version | unlisted                             |

## Notes (non-blocking)

- accept: `ProfileId::parse` checks version nibble 4 only, not the RFC 4122 variant (`8–b`); a v4-with-NCS-variant id passes. Suggest also `get_variant() == Variant::RFC4122` and a T26 row — cheap, in scope of "malformed id".
- accept: `UnknownKey.key` keeps a short key like `jsmith`; a user would have to type personal data as a key. Flag: personal-data-in-logs edge.
- accept: hostname `0x7f000001` (last label not all digits) passes as LDH and resolves as IPv4 in inet_aton-style resolvers; KL2 (shape-only) covers it, no injection.
- accept: architecture.md:38–39 and app.md:81 say "versioned serde"; writes still use serde and reads use toml's parser, so the sentence stays roughly true.
- accept: whitespace-only `name` (e.g. `" "`) is accepted; AC is silent.
- accept: macOS `fsync` is not `F_FULLFSYNC`; durability is OS-level, AC says fsync.

## Commands run

| command                                                       | exit |
| ------------------------------------------------------------- | ---- |
| git fetch origin                                              | 0    |
| git rev-parse HEAD; git log -1 --format=%H -- 001-log-plan.md | 0    |
