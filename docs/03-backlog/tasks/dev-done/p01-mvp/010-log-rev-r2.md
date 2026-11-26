verdict: FAIL
mode: normal
pass_sha: 61f21fb

# 010 review, round 2 (normal)

I did not run the full gate, by policy. Scoped to the diff `origin/dev...61f21fb` via the new and changed tests. `run: quick`, so 4.2 `test-related` was skipped by the spawn rule. Round 2 rules apply (`git diff 9dfb3e1 HEAD` for the changed lines).

## 4.0 Reuse check (app)

```
reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:
```

## 4.1 New and changed tests (run on the branch's working tree)

| run | result |
| --- | --- |
| `cargo fmt --all -- --check` | 0 |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | 0 |
| core `test(marker) \| test(cancelled_drop) \| test(transition_matrix) \| test(user_actions_stop_policy)` | 9 passed |
| core `test(reconnect::)` | 18 passed |
| agent `--test reconnect_flow` (incl. T34, T35, T36) | 15 passed |
| agent `--lib --test menu_flow` | 59 passed |
| `make security` | all scanners passed |
| `node scripts/claims-scan.mjs` | 99 lines, all under `docs/03-backlog/` (plan/log prose) |

Plan check (Fix Round 2): steps 1–4 are built as planned. `Policy::new(cancelled)` is the only constructor (`Default` removed). The trigger arm refuses `(p, at) == cancelled`. The `cancel()` arm is the only place that writes `cancelled` and `RememberCancel`. The driver loads the marker before its first message and awaits the save. D14–D18 are applied. r1 F1's sibling table maps to T32/T33/T34 rows, which ran green and assert what the probe asserted. The class sweep is present.

## Findings

### F1 (low, blocking: defect in lines new since r1; absolute claim broken by a probe, check i) `marker::load` checks the path, then opens it by path: a swapped-in symlink is followed, and a swapped-in FIFO blocks the Reconnect policy driver for the whole run

- Where: `crates/core/src/reconnect/marker.rs` `load`. `fs::symlink_metadata(&path)` checks the file type and size, then `File::open(&path)` opens the path again, which follows symlinks and blocks on a FIFO. The driver awaits it before its first message: `crates/agent/src/runtime/reconnect.rs` `Policy::new(load_marker(..).await)`.
- What's wrong: (1) The module doc claims that "`load` reads the file without following a symlink at the file's path". A probe breaks that claim. (2) Known limit 11 says an unreadable marker "is read as none". If a FIFO is swapped in, `open` instead blocks forever on the blocking pool, so the driver never builds its policy. No reconnect, resume or `Cancel reconnect` works for the rest of that Agent run. This needs a same-uid process writing into the 0700 data directory during the window, which is why the severity is low.
- Reproduced (temporary core probe, deleted):
  - A thread flips `reconnect.toml` between a regular file (`at = 1`) and a symlink to a valid marker outside the directory (`at = 7`). After 506 loads, `load` returned `Ok(Some(at = 7))`, so it read through the symlink.
  - The same flip with a FIFO: `load` hung. `sample` showed the thread blocked in `ocui_core` → `File::open` → `__open`, and the process had to be killed.
- Fixed looks like: open once with `O_NOFOLLOW | O_NONBLOCK` (`OpenOptionsExt::custom_flags`), then run the regular-file and size checks on the opened handle (`file.metadata()`), not on the path. ELOOP / not-a-file → `NotRegularFile`. Add a permanent test that plants a FIFO and a symlink and calls the open path directly. A deterministic way is to test the fd-based check helper, or to assert that `load` on a FIFO returns within a timeout with the type check moved after open.
- Class: check-then-use on a path (TOCTOU) when reading external input from disk.

| shape | result |
| --- | --- |
| symlink swapped in between check and open | followed, `Ok(Some(other drop))` → FAIL |
| FIFO swapped in between check and open | `open` blocks forever → FAIL |
| static symlink at the path | `NotRegularFile` (T31, T35) pass |
| static FIFO at the path | `NotRegularFile` (probe) pass |
| static directory at the path | `NotRegularFile` (T31) pass |
| file larger than the cap | `TooLarge`; read is capped by `take(MAX + 1)` (T31) pass |

Probe code (`needs permanent test`; adapt to the fixed API):

```rust
// FIFO at the path must not block load (after the fix: refused via O_NONBLOCK/fstat)
let dir = tempfile::tempdir().unwrap();
let path = dir.path().join(MARKER_FILE_NAME);
assert!(std::process::Command::new("mkfifo").arg(&path).status().unwrap().success());
// race variant used in review: a thread renames a regular file and a fresh FIFO over `path`
// in a loop while another calls marker::load(dir) with a 3 s recv_timeout watchdog → hung.
```

## Probes (new or differing from the impl log)

| probe | result |
| --- | --- |
| save with `reconnect.toml` a symlink to an outside file | target untouched; the symlink is replaced by a 0600 regular file (pass) |
| save with `.reconnect.toml.tmp` a symlink to an outside file | target untouched; the marker is written (pass) |
| save over an existing 0644 `reconnect.toml` | result is 0600 (pass) |
| save with the temp path a directory | `Err(Io(PermissionDenied))`, old marker kept (pass; Known limit 11) |
| decode: BOM, CRLF, hex `at = 0x10` | accepted (valid TOML; no unknown keys; note only) |
| decode: inline-table id, dotted extra key, `at` > i64::MAX, `schema_version = 1.0`, array id, nil UUID, braced UUID, trailing NUL | each `Malformed` (pass) |
| symlink swap race on load | followed: F1 |
| FIFO swap race on load | hang: F1 |
| marker log lines (`reconnect_marker_saved` / `_save_failed` / `_unreadable`) | carry the event and error kind only, no Profile id or path (read; T36 asserts the save-failed line) |

State matrix: not applicable (not `security_sensitive`, no row-lock re-check).

## Notes (non-blocking)

- N1 defer (follow-up task for the Profile store, task 004 code): `profiles.rs` / store `read_file` uses the same path-check-then-open pattern (`fs::metadata` + `is_file`, then open). It is a sibling of F1's class in pre-existing code that this diff doesn't touch. Round 1 didn't see it because it is outside this task.
- N2 accept: `data_dir()` returns the Profile directory even when `open_at_startup` refused it (for example a symlinked directory). The marker is then written through it. Same uid, no secret; the impact is Known limit 11 at most.
- N3 accept: decode accepts a BOM, CRLF and hex integers. These are valid TOML for the same three keys.

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin` | 0 |
| `git diff --stat origin/dev...HEAD`, `git diff 9dfb3e1 HEAD -- <paths>` | 0 |
| `node scripts/test-evidence.mjs check --app app --task-doc <010 doc>` | 1 (reuse: no) |
| `make x CMD="cargo fmt --all -- --check"` | 0 |
| `make x CMD="cargo clippy --workspace --all-targets --all-features -- -D warnings"` | 0 |
| `make x CMD="cargo nextest run -p ocui-core -E 'test(marker) \| test(cancelled_drop) \| test(transition_matrix) \| test(user_actions_stop_policy)'"` | 0 |
| `make x CMD="cargo nextest run -p ocui-core -E 'test(reconnect::)'"` | 0 |
| `make x CMD="cargo nextest run -p agent --test reconnect_flow"` | 0 |
| `make x CMD="cargo nextest run -p agent --lib --test menu_flow"` | 0 |
| `make x CMD="cargo test -p ocui-core --test zz_probe_010 -- --nocapture --test-threads=1"` (temporary probe) | 0 |
| `make x CMD="cargo test -p ocui-core --test zz_probe_010 p_load_fifo_race_hangs -- --nocapture"` (temporary probe) | hung, killed (F1) |
| `make security` | 0 |
| `node scripts/claims-scan.mjs` | 0 |
