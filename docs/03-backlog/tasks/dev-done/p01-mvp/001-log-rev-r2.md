verdict: PASS (scoped)
mode: scoped
pass_sha: fb53563550d337db4afe45099c09faf7500eddba
run: quick

# 001 — code review, round 2 (scoped)

The full gate was not run, by policy. This review covers only the listed scope:
`git diff a4ae9d7..fb53563` for (1) r1 F1, the T33 rows (a401222, cb71b61); (2) the dev merge
a75d996 (task 003 logging) and its conflict resolutions; (3) 6a25c81, the `profiles_startup.rs`
fix. Run level quick: preflight and test-related were not run. I ran no tests myself. The test
evidence is the implementer's run at 6a25c81: fmt, clippy `-D warnings`, the
`--no-default-features` check and the workspace nextest, 190 passed, exit 0. HEAD fb53563
differs from 6a25c81 only in `001-log-imp-r2.md`. `origin/dev` is 0 commits ahead of HEAD.

## 4.0 reuse check (app)

reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:

## Scope results

### (1) r1 F1: fixed

- `crates/core/src/profile/test_shapes.rs` (`#[cfg(test)]`) holds the tables: `CONTROL_CHARS`,
  `LEADING_DASH`, `REFUSED_PROTOCOLS`, `REFUSED_URLS` (48 rows), `refused_long_urls` (3 rows) and
  `refused_fingerprints` (14 rows). T02, T03, T05, T07 and T09 iterate these tables. I compared
  them with the r1 inline rows: nothing was dropped. The 64-byte label and over-253-byte host
  moved into `refused_long_urls`, plus a 2049-byte stored form.
- T33 (`hostile_field_values_in_file_are_refused`) writes every row of `refused_field_shapes()`
  into a file, plus `auth_group = ""` and timeout 9. Values are escaped by `toml::Value`. The row
  count is pinned at 100: 24 + 4 + 5 + 14 + 51 + 2. The test asserts the exact
  `Invalid{line of the value, Some(id), field, reason}`, `assert_no_values`, and that no value of
  4 or more bytes appears in Display or Debug.
- Check b: every row of r1 F1's sibling table is now a T33 row. That covers `file:///etc/passwd`,
  `javascript:`, `h?x=1`, `h#f`, `" h"`, `"h "`, `-h`, `https://:443`, `https://[::1` and the NUL
  byte. It also covers `\r`, ESC and C1 characters × 3 text fields, URL-safe and unpadded
  fingerprints, and `protocol = ""`. The plan's T33 row and the `## Fix Round 2` row match what
  was built.
- Class sweep (impl r2): finding → rule → siblings T02/T03/T05/T07/T09/T22/T23/T65. This is
  present and holds.

### (2) merge a75d996: no defect

- Each conflict kept both sides, and I checked every hunk with `git show --cc`. The files are
  `Cargo.toml` (workspace deps), `crates/core/Cargo.toml` (deps and description),
  `crates/agent/Cargo.toml` (`tracing-subscriber` added as a dev-dep, used by the
  `profiles.rs` tests), `core/src/lib.rs` (the `logging`, `profile` and `redact` modules plus the
  doc), and `boundaries.rs`. The `boundaries.rs` allow-list is the union of 003 and 001,
  `idna secrecy serde serde_json thiserror toml tracing tracing-appender tracing-subscriber uuid`,
  with its comment updated. The rest are `platform/{mod,macos}.rs` (both exports and both
  functions, with the `compile_error!` text naming all three), `tray_quit.rs` (HOME is a temp dir
  and the comment covers both reasons) and the architecture.md map (both `profile/` and the
  003 lines).
- `main.rs` merged cleanly. Logging is initialised first, then the profile store is opened on
  the menu-bar path only. The profile log lines now go to the rolling file under
  `$HOME/Library/Logs/<bundle id>/`. They stay value-free (Display of `LoadError` / `OpenError`).
- `make security` passed on the merged HEAD. I re-fetched `.security-db` first, because
  `make security` stopped at "advisory-db missing" before anything was scanned.

### (3) 6a25c81: correct

- `profiles_startup.rs` now reads stderr plus every file in `ocui_core::logging::agent_log_dir(home)`.
  The assertions are unchanged. The test cannot pass vacuously: a missing log fails the
  `contains` asserts. The marker check now also covers the persisted log file, which makes it
  stronger.

## Probes (F1 class, at least 5 sibling shapes; new)

| #     | shape                                                                                                                                                                                     | result                                                     |
| ----- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------- |
| R2-P1 | 9 §8b shapes (`file:///etc/passwd`, `h?x=1`, `-h`, `https://[::1`, `http://h`, `--authgroup=x`, auth_group `-x`, `ANYCONNECT`, `sha1:abc`) as TOML literal strings `'…'` through `decode` | each `Invalid{line, Some(id), field, expected reason}`     |
| R2-P2 | same 9 as multi-line literal `'''\n…'''`                                                                                                                                                  | each `Invalid`, line = the key's line                      |
| R2-P3 | same 9 through `ProfileStore::open` (file on disk)                                                                                                                                        | `load_error()` = the same `Invalid`                        |
| R2-P4 | same 9 through `ProfileStore::add`                                                                                                                                                        | `Invalid(FieldError{field, reason})`, file bytes unchanged |
| R2-P5 | same 9 through `ProfileStore::update`                                                                                                                                                     | `Invalid(FieldError{field, reason})`, file bytes unchanged |

## Not reviewed (scoped)

- The rest of the task-001 code (reviewed in r1; unchanged since a4ae9d7 apart from the files above).
- Task 003's own code that came in through the merge: it was reviewed in task 003. I checked
  only its interaction with 001, which is `main.rs` order, HOME, the log sink and
  `boundaries.rs`.
- Task docs 017–027 and the 003 logs that came in through the merge.

## Notes (non-blocking)

- N1 accept: the merge left two HOME readers that apply the same rule, `platform::app_support_dir`
  (001) and `home_var` + `classify_home` (003). Defer: unify them in the next task that touches
  agent start-up (009).
- N2 [wording], defer to the orchestrator: `001-log-plan.md:197`, the T65 row reads
  `stderr has \`profiles_load_failed\` + field`. Replace it with
`the Agent's log (stderr + \`$HOME/Library/Logs/<bundle id>/\` files) has \`profiles_load_failed\` + field`,
  because 6a25c81 reads the log file. This is a plan text row; the test is right.

## Commands run

| command                                                                                                                                                                                                                                                                           | exit                                  |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------- |
| `git fetch origin`; `git log --oneline -8`; `git diff --stat a4ae9d7 HEAD`; `git show a75d996 --cc -- <conflicted files>`; `git show 6a25c81`; `git diff a4ae9d7 a401222 -- crates/core/src/profile`; `git diff --stat 6a25c81 HEAD`; `git rev-list --count HEAD..origin/dev` (0) | 0                                     |
| `node scripts/test-evidence.mjs check --app app --task-doc …/001-profile-model-and-profiles-toml-store.md`                                                                                                                                                                        | 1 (reuse: no)                         |
| `make security` (first try: `.security-db` missing)                                                                                                                                                                                                                               | 2                                     |
| `make security-db`                                                                                                                                                                                                                                                                | 0                                     |
| `make security`                                                                                                                                                                                                                                                                   | 0 (all scanners passed)               |
| `node scripts/claims-scan.mjs`                                                                                                                                                                                                                                                    | 0 (135 lines, all task-doc/log files) |
| probe crate `/tmp/rev001r2` (path dep on `crates/core`), `cargo +1.100.0 run -q` (R2-P1–P5; deleted)                                                                                                                                                                              | 0                                     |
