verdict: FAIL
mode: scoped
pass_sha: ec697db

# 003 — review, round 2 (scoped, run: quick)

Full gate not run, by policy. Run level quick: no preflight, no baseline, no `test-related`.
Scope: r1 normal F1 (fix d768a0e) and r1 sec finding 1 [wording] README:46 (f7b6bf0). Diff read: `git diff e4f426c..ec697db`.

## 4.0 Reuse check (app)

- reuse: no
- reason: no `.test-evidence.json`; the tree is dirty (orchestrator's `003-log-orch.md`, `003-log-usage.md`)
- retried: (none)

## Tests

- `cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings`: pass.
- `cargo nextest run -p ocui-core -E 'test(~rolling::)'`: 17 passed. These include the 4 new tests: `failed_open_drops_only_that_line_and_the_next_write_opens_again`, `failed_open_at_the_utc_roll_drops_only_that_line`, `unwritable_dir_fixed_before_the_next_line_gets_that_line` (the r1 R12 probe, now permanent) and `write_error_mid_day_drops_only_that_line`. T25 (planted non-file) still passes.

## Scope results

| item                             | status  | evidence                                                                                                                                                                                                                                                    |
| -------------------------------- | ------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| r1 F1, failed open drops the day | fixed   | `try_open`: a failed `lstat` (not NotFound) or open leaves the day not full, and the next write retries. A planted non-file still marks the day full (G5). The 4 tests assert what the r1 probe asserted. KL9 and the `RollingFile` doc now match the code. |
| r1 sec 1 [wording] README:46-47  | applied | The text matches the security log's replacement word for word. Probe: dir `0700` with an ACL denying `add_file,write` → agent exit 1, no `log_dir_unusable`, no file. "drops lines silently" holds.                                                         |

## Sibling probes (temporary file, deleted)

| shape                                                             | result                                                                                    |
| ----------------------------------------------------------------- | ----------------------------------------------------------------------------------------- |
| `lstat` fails with `EACCES` (dir `0600`), then fixed              | next line written                                                                         |
| open fails, then a symlink to a victim is planted at today's name | not followed; victim unchanged; the day stays dropped even after the link is removed (G5) |
| open fails, then a dir is planted at today's name                 | not written into                                                                          |
| 1 000 failed lines, then fixed, then 11 000 × 1 KiB lines         | no failed line in the file; file ≤ 10 MiB; ends with one `log file full`                  |
| open fails at the UTC roll                                        | covered by a new test (run)                                                               |
| write error mid-day                                               | covered by a new test; the later line is written (run)                                    |

## Findings

### F1 — [process] Test table has no rows with `source` r1 F1

- Where: `docs/03-backlog/tasks/p01-mvp/003-log-plan.md` `## Test Table`. The four tests appear only in `## Fix Round 2`. Round-2 check b needs a Test table row with `source` = the finding (closed list item 5: a log row missing).
- Closes it: add these rows to the Test table:
  - `| r1 F1 open fails mid-day | rolling::tests::failed_open_drops_only_that_line_and_the_next_write_opens_again; rolling::tests::unwritable_dir_fixed_before_the_next_line_gets_that_line | pass (d768a0e) |`
  - `| r1 F1 open fails at the UTC roll | rolling::tests::failed_open_at_the_utc_roll_drops_only_that_line | pass (d768a0e) |`
  - `| r1 F1 write error mid-day | rolling::tests::write_error_mid_day_drops_only_that_line | pass (d768a0e) |`
  - `| r1 F1 planted non-file still drops the day | T25 rolling::tests::planted_symlink_or_dir_at_todays_name_is_not_written | pass (d768a0e) |`

## Notes (non-blocking)

- accept: with the dir persistently unwritable, every line costs one `lstat` and one open on the worker thread, with no back-off. The calling thread never waits (lossy queue), so this is fine.
- accept: `unwritable_dir_fixed_before_the_next_line_gets_that_line` would fail if run as root (root ignores `0500`). The suite isn't run as root.

## Not reviewed

Everything outside the two scope items. r1 notes N1–N4 and the sec log's N1–N3 were not re-checked.

## Commands run

| command                                                                                                                                        | exit               |
| ---------------------------------------------------------------------------------------------------------------------------------------------- | ------------------ |
| `git fetch origin`                                                                                                                             | 0                  |
| `make x CMD="cargo nextest run -p ocui-core --no-fail-fast -E 'binary(zz_review_probe2) \| test(~rolling::)'"` (21 passed; probe file deleted) | 0                  |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo build -p agent -q"`      | 0                  |
| ACL README probe (built agent, temp `HOME`)                                                                                                    | agent 1 (expected) |
| `node scripts/claims-scan.mjs -- README.md crates/core/src/logging/rolling.rs`                                                                 | 0                  |
