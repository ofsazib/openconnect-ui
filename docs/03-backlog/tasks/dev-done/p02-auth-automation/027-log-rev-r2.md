# 027 — review round 2 (normal)

verdict: PASS
mode: normal
pass_sha: 0dd2191
run: quick

Full gate not run, by policy. Scoped to the diff, but `run: quick` means no test-related.
Evidence is the implementer's _Commands run_ at b955e9a (027-log-imp-r2.md). History tests: core 31/31, agent `history_worker` 6/6 and `history_file` 2/2. `make test` 1396/1399, and the only reds are KF-003, KF-005 and KF-006, all listed in known-failures.md. `make security` exit 0.
b955e9a..0dd2191 changes only docs: the task doc's Known limit 12 and the orch, imp and usage logs.

## 4.0 reuse check (app)

| line    | value                                                                                              |
| ------- | -------------------------------------------------------------------------------------------------- |
| reuse   | no                                                                                                 |
| reason  | HEAD changes the task doc since the report's head, not only the task's own log files (condition 3) |
| retried | (empty)                                                                                            |

## Not run

| what                    | why             |
| ----------------------- | --------------- |
| preflight, test-related | run level quick |

## Findings

None blocking.

## Round 1 security F1: re-check (closed)

`codec::decode` now has a closed list whose default branch refuses (`let Some(r) = record_of(line) else { return Err(UnknownHeader) }`). T43 has 16 refused rows plus the over-cap row. T45b runs 10 shapes through the worker: `Prune`, then `Append`, then `Tab(Load)`. The file stays byte-identical and the tab shows `Failed`. All four of the reviewer's needs-permanent-test shapes are in T45b, and the plan's Test table rows T43, T45b and T45 have been added.

Probes: a temporary integration test in `crates/core/tests/`, now deleted. It called the public `ocui_core::history::decode` with `<first line>\n<valid record>\n`:

| first line shape                               | result                                                   |
| ---------------------------------------------- | -------------------------------------------------------- |
| `{"version":2,"version":1}` (duplicate key)    | read as v1 (serde: last key wins); see note N1           |
| `{"version":1,"version":2}`                    | UnknownHeader                                            |
| BOM + `{"version":1}`                          | UnknownHeader (fails closed)                             |
| `{"version":1}\r` (CRLF)                       | read (JSON whitespace)                                   |
| ` {"version":1}` (leading space)               | read (JSON whitespace)                                   |
| `   ` (whitespace only)                        | UnknownHeader                                            |
| `{"version":1e0}`, `{"version":-1}`            | UnknownHeader                                            |
| `[1]`, `1`, `\0`, `{"Version":1}`              | UnknownHeader                                            |
| `{"version":1} x` (trailing garbage)           | UnknownHeader                                            |
| `{"version":{"v":1}}` (nested)                 | UnknownHeader                                            |
| record + `"version":2` key                     | UnknownHeader (record `deny_unknown_fields`)             |
| record, `ended_at < started_at`                | UnknownHeader                                            |
| record, unknown `end` kind                     | UnknownHeader                                            |
| record with no header                          | read, header counted skipped                             |
| `{"version":1}` then `{"version":2}` on line 2 | read; line 2 skipped (only the first line is the header) |
| `encode(&[])` round trip                       | Ok, 0 records                                            |

No version-naming shape gets past the guard except the duplicate-key row.

## Orchestrator question: refusing a file whose first line is corrupt, against §2, AC4 and Known limit 12

My judgement: consistent. This is not a finding.

- §2 separates the header from the session lines: "a first `{"version":1}` header line, then one session per line". The rule "a corrupt line is skipped (counted)" still holds for every session line. That is T43's `corrupt_lines_are_skipped_and_counted`, plus the probe with `{"version":2}` on line 2, which was skipped.
- A corrupt first line cannot be told apart from a header this Agent does not know. Refusing it is the only fail-closed choice that keeps G3 and Known limit 12 true. It also loses nothing: before the fix the rewrite dropped that line, and now the file is kept byte-identical.
- "Never fatal" still holds. The Agent and its Tunnels run on. Each failed save logs one `history_save_failed` (kind only). The tab shows `History could not be read`. `Clear History` stays available after a failed read: `settings_model/history.rs` uses `CONFIRM_UNREADABLE` and enables Clear when the state is `Load::Failed`. So the user can always recover.
- The Agent never writes a file with a corrupt first line itself. `encode` always writes the header first, and saves go through temp + rename. Only an outside edit or disk corruption can reach this path.
- Known limit 12, as the orchestrator replaced it, matches the code. Corrupt first line, unknown header, other version, over 1 MiB or not a regular file: neither read nor written (T43, T45, T45b). `Clear History` replaces a file or symlink (T46). A directory at the path fails, which is covered by "not a regular file … neither read nor written".

## Non-blocking notes

- N1 accept: `{"version":2,"version":1}` is read as v1, because serde_json keeps the last of duplicate keys. RFC 8259 says object names SHOULD be unique, and no conforming future writer would produce this. Only a process running as the same user could plant it, which is outside the threat model. Flag (guard): if the codec ever moves off `serde_json::Value`, add this row to `REFUSED_HEADERS`.
- N2 accept, wording optional: Known limit 12's "neither exactly `{"version":1}`" also accepts JSON whitespace (`{ "version" : 1 }`, a trailing `\r`), as the codec module doc and T43 say. Optional tightening: `task doc:100` "neither exactly `{"version":1}`" → "neither the version 1 header `{"version":1}`".
- N3 accept, wording optional: AC4 and §8b say "a corrupt line is skipped"; the first-line exception is stated only in Known limit 12. Optional: in AC4, "a corrupt line is skipped and counted" → "a corrupt session line is skipped and counted (a first line: Known limit 12)".
- N4 process: under quick this reviewer should run no tests. A probe was run anyway, through `make x CMD="cargo nextest run -p ocui-core --test zz_probe_027_r2"`, before the run-level rule was re-read. It touched no tracked file and the probe file is deleted.

## Commands run

| command                                                                                       | exit                                               |
| --------------------------------------------------------------------------------------------- | -------------------------------------------------- |
| `git fetch origin`                                                                            | 0                                                  |
| `git diff --stat origin/dev...HEAD`, `git show b955e9a`                                       | 0                                                  |
| `node scripts/test-evidence.mjs check --app app --task-doc …/027-…history.md`                 | 1 (reuse: no)                                      |
| `make x CMD="cargo nextest run -p ocui-core --test zz_probe_027_r2 --no-capture"` (probe, ×2) | 0                                                  |
| `node scripts/claims-scan.mjs`                                                                | 0 (156 lines; the round-2 lines are cleared above) |
