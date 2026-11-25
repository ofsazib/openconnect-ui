verdict: FAIL
mode: normal
pass_sha: e4f426c

# 003 — review, round 1 (normal, run: quick)

Full gate not run, by policy; scoped to the diff. Run level quick: no preflight, no baseline, no `test-related` (4.2 skipped by the run level).

## 4.0 Reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## New tests (4.1)

- `cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings`: pass. Deferred plan-review item confirmed: no `std::env::home_dir` in the diff (`platform::home_var()` reads `HOME` via `var_os`); clippy clean.
- nextest, the impl log's filter: 96 run, 96 passed, 31 skipped. `cargo test --doc -p ocui-core`: 2 passed (the `compile_fail` one included).
- `make security`: pass (advisories, bans, licences, sources, osv-scanner, gitleaks/semgrep: "all scanners passed").
- Test table vs diff: every row's test exists and asserts what the row claims; no gaps against §6, §8, §8b, §13, §9b.

## Findings

### F1 — A failed open of the day's file drops every line until the next UTC day, but Known limit 9 and the `RollingFile` doc say it drops "that line"

- Where: `crates/core/src/logging/rolling.rs` `open_day` (the `_ =>` arm sets `writer: None, full: true`) and `write` (the day isn't reopened until the date changes). Claims it breaks: task doc §8 Known limit 9 ("A failed open or write (disk full, permissions) drops that line silently"), `rolling.rs` `RollingFile` doc ("a line that can't be written (open or write error, …) is dropped").
- Reproduced (probe, real filesystem): log dir `0500`; `RollingFile::new(spec, clock at 2026-11-25)`; write `first` (open fails `EACCES`); `chmod 0700`; write `second`, `third`; flush → the dir has no file and no line. `second`/`third` are lost, and so is every later line that day, though the open would now work. The same applies to a disk-full or EMFILE error at the 00:00 UTC roll: the whole day is lost even after space is freed.
- Fixed looks like: either (a) code: an open error (not a planted non-file, which G5 rightly drops for the day) leaves the day not full and retries the open on a later write (rate-limited if needed), with a test that uses the `with_opener` seam (fails once, then succeeds) and asserts the later line is in the file; or (b) the claim is changed to match the code (KL9 and the `rolling.rs` doc: "a failed open drops the rest of that UTC day's lines; a failed write drops that line"), plus a test that pins the behaviour. (b) leaves the §4c "disk full → … app keeps running" true but loses a day of logs after a transient error, so this is not tagged `[wording]`.
- Class: claim about what an I/O error drops vs what the writer does.
- Siblings:

| shape                                                                               | result                                                                        |
| ----------------------------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| open fails `EACCES`, dir fixed before the next line (probe)                         | whole day dropped: claim broken                                               |
| open fails at the UTC roll (same code path as above; dir `0500` at the date change) | whole day dropped                                                             |
| planted symlink / dir at today's name (T25, run)                                    | day dropped, by design (G5); matches the plan                                 |
| write error mid-day (T26, run: failing writer)                                      | `write` returns `Ok(len)`; T26 does not assert that a later line gets through |
| restart after the dir is fixed (new process)                                        | a fresh `RollingFile` opens again: lines resume                               |

- Probe (needs permanent test, in `rolling.rs` tests or `crates/core/tests/`):

```rust
let tmp = tempfile::tempdir().unwrap();
let dir = tmp.path().join("logs");
fs::create_dir(&dir).unwrap();
fs::set_permissions(&dir, fs::Permissions::from_mode(0o500)).unwrap();
let mut w = RollingFile::new(&spec(&dir, MAX_FILE_BYTES), FakeClock::at("2026-11-25"));
w.write_all(b"first\n").unwrap();
fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
w.write_all(b"second\n").unwrap();
w.flush().unwrap();
// KL9 as written: "second" is in agent.log.2026-11-25. Today: no file exists.
```

## Probes

| #   | probe                                                                                                                                                                                                                                       | result                                                                                        |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- |
| R1  | agent `--log-level=INFO`, `=tr`, `=Warn`, `= info`, repeated `--log-level warn --log-level debug`                                                                                                                                           | exit 2, no file under `HOME`                                                                  |
| R2  | helper `--log-level=INFO`, `=tr`, repeated flag                                                                                                                                                                                             | exit 2, no socket bound                                                                       |
| R3  | agent `--log-level=warn` (valid, `=` form)                                                                                                                                                                                                  | runs (exit 1, no Helper)                                                                      |
| R4  | agent, log dir pre-exists `0755` holding today's file at `0644`                                                                                                                                                                             | dir `0700`, file `0600`, `started` line appended                                              |
| R5  | agent, log dir a symlink to a victim dir, `--log-level error`                                                                                                                                                                               | one `WARN … log_dir_unusable reason=Symlink`, no path; victim empty, mode unchanged; app runs |
| R6  | agent, `HOME` with trailing `/` and with `..`                                                                                                                                                                                               | one file at the expected place                                                                |
| R7  | `RollingFile` at 23:59:59 then 00:00:00 UTC                                                                                                                                                                                                 | two files, `2026-11-24` and `2026-11-25`                                                      |
| R8  | real 10 MiB cap, 11 000 lines of 1 000 bytes                                                                                                                                                                                                | file 10 485 014 bytes (≤ 10 485 760), ends with exactly one `log file full`                   |
| R9  | 9 future-dated planted files (`2090…2098`) + today                                                                                                                                                                                          | 7 files remain, today's kept                                                                  |
| R10 | redaction siblings through `capture_logs()`: `Option`, `Vec`, `Arc`, `Result::Err`, tuple, `SecretBox<Vec<u8>>`, `Redacted<SecretString>`, `HashMap` value, `Box<dyn Error>` `%`/`?`, `Redacted` with width/fill/precision/alt, span fields | all `[REDACTED]` / `[redacted]`; no planted value; positive controls present                  |
| R11 | hard link at today's name to a file outside the log set (Agent spec, temp dir)                                                                                                                                                              | the target is appended to and set to `0600` (see note N1)                                     |
| R12 | transient open failure, then fixed                                                                                                                                                                                                          | FAIL: F1                                                                                      |

## Notes (non-blocking)

- N1 accept (guard): R11 shows `open_log_file` follows a hard link and `fchmod`s its target. For the Agent this is the same user. For the Helper, `/Library/Logs` is `root:wheel 0755` on this host, so only root can plant one; plan review already accepted this. Flag: re-check if the Helper's log dir parent changes.
- N2 accept: `prepare_dir` sets the exact mode, widening as well as narrowing (impl-log deviation). For the Agent the result is `0700`, for the Helper `0755`, both the spec's modes.
- N3 accept: the fallback warning goes through its own WARN-level subscriber, so it shows at `--log-level error` (R5). Justified deviation.
- N4 accept: `hostile.rs` now waits with `stderr_with(needle)` before its absence checks; the positive control is the same, so the test isn't weaker.

## Commands run

| command                                                                                                                 | exit                |
| ----------------------------------------------------------------------------------------------------------------------- | ------------------- |
| `git fetch origin`                                                                                                      | 0                   |
| `node scripts/test-evidence.mjs check --app app --task-doc …/003-rolling-log-files-with-secrets-redacted-by-type.md`    | 1 (reuse: no)       |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings"`          | 0                   |
| `make x CMD="cargo nextest run --workspace --no-fail-fast -E '<impl log filter>' && cargo test --doc -p ocui-core"`     | 0                   |
| agent/helper CLI and end-to-end probes R1–R6 (built binaries, temp `HOME`)                                              | — (results above)   |
| `make x CMD="cargo nextest run -p ocui-core --no-capture -E 'binary(zz_review_probe)'"` (temporary probe file, deleted) | 100 (R12 fails: F1) |
| `node scripts/claims-scan.mjs`                                                                                          | 0                   |
| `make security`                                                                                                         | 0                   |
