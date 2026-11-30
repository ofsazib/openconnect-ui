# 027 — security pass, round 1

verdict: FAIL
mode: security
pass_sha: 2909763a88a6bf7c956417c101aacbd7271674bd
run: quick (no preflight, no test baseline, no test-related, by run level; full gate not run, by policy)

Scope: the security surface only (`.claude/reviewer-rare.md` → _Security pass_): guards G1–G5,
`platform/ifstats.rs` `unsafe` (ADR 0009), `runtime/history_file.rs`, `runtime/history_worker.rs`,
`history::codec`, new log lines, file mode and atomic write, `UserStepMsg`. 4.0–4.2 and checks a–g
are the normal review's.

## Findings

### F1 — version guard fails open: a `history.jsonl` of another version whose header is not exactly `{"version":<u32>}` is rewritten as v1 at start (Known limit 12 broken)

- Where: `crates/core/src/history/codec.rs` `decode`, the `None =>` arm of the header match (a
  first line that is not exactly a `Header` is counted as "missing header" and the file is read
  on), plus `crates/agent/src/runtime/history_worker.rs` `Prune` (writes when `skipped > 0`).
- What: Known limit 12 and G3 claim "a `history.jsonl` of another version … is neither read nor
  written". Only the exact shape `{"version":<n fitting u32>}` is refused. Any other first line
  that names a version is read as v1; its v2 lines that don't parse as v1 records are dropped and
  the file is replaced by a v1 file on the next start (`Prune`) or session end (`Append`).
  Data loss of the user's history on a downgrade; the absolute claim is false.
- Reproduced: temporary probe (deleted) running `HistoryJob::Prune` over `<header>\n<valid v1 line>\n`.
- Class: fail-open default of the version check. Fixed looks like: in `decode`, a first line that
  parses as a JSON object carrying a `version` key whose value is not exactly the integer 1
  (or carrying other keys beside `version`) → `UnknownVersion` (nothing read, nothing written);
  only a first line with no `version` key keeps today's "missing header, skipped" path. Add the
  sibling rows below to T43/T45 as a table. (If the orchestrator rules the current contract is
  intended, the alternative is wording: Known limit 12 → "A `history.jsonl` whose first line is
  exactly `{"version":n}` with n ≠ 1, …; any other first line counts as a skipped line and the file
  is rewritten as version 1".)

| first line (shape)                      | result                                       |
| --------------------------------------- | -------------------------------------------- |
| `{"version":2}`                         | refused, file untouched (correct)            |
| `{"version":2}` (padded)                | refused, untouched (correct)                 |
| `{"version":2,"compat":1}`              | **rewritten as v1**                          |
| `{"version":"2"}`                       | **rewritten as v1**                          |
| `{"version":4294967296}` (u32 overflow) | **rewritten as v1**                          |
| `{"version":2.0}`                       | **rewritten as v1**                          |
| `{"schema":2}` (no version key)         | rewritten as v1 (acceptable: missing header) |
| `{"version":1,"x":1}`                   | rewritten as v1 (acceptable either way)      |

needs permanent test (agent `tests/`, uses the public worker API):

```rust
for h in [r#"{"version":2,"compat":1}"#, r#"{"version":"2"}"#, r#"{"version":4294967296}"#, r#"{"version":2.0}"#] {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(HISTORY_FILE_NAME);
    let content = format!("{h}\n{}\n", serde_json::to_string(&rec()).unwrap());
    std::fs::write(&path, &content).unwrap();
    let (tx, _rx) = std::sync::mpsc::channel();
    let deps = HistoryDeps { dir: Some(dir.path().to_owned()), ..HistoryDeps::none() };
    let w = HistoryWorker::spawn(deps, Arc::new(ChanSink(Mutex::new(tx)))).unwrap();
    assert!(w.send(HistoryJob::Prune { wall: WALL }));
    assert!(w.finish());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), content, "{h}");
}
```

## Probes

| probe                                                                                                             | result                                                                         |
| ----------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------ |
| Threat matrix rows (T19, T43–T46, T49, T35/T68)                                                                   | covered by the implementer's named tests; not rerun (security pass, run quick) |
| symlink at the temp name `.history.jsonl.tmp` → victim file                                                       | `save` Ok, victim untouched (temp removed, `O_EXCL` create)                    |
| symlink at `history.jsonl` → victim                                                                               | `save` Ok, link replaced by rename, victim untouched                           |
| hard link at `history.jsonl` to another file                                                                      | `save` Ok, other file untouched                                                |
| directory at the temp name                                                                                        | `save` → `Io(PermissionDenied)` (see N2)                                       |
| socket at the path                                                                                                | `load` → `NotRegularFile`                                                      |
| 0000 file at the path                                                                                             | `load` → `Io(PermissionDenied)`, no panic                                      |
| file exactly 1 MiB / 1 MiB + 1                                                                                    | `Ok` / `TooLarge`                                                              |
| pre-existing 0644 file, `Append`                                                                                  | rewritten 0600                                                                 |
| file content after `Append`                                                                                       | ids, numbers, end kind only; no IP/server/username/SSID                        |
| line: duplicate `profile_id`                                                                                      | skipped                                                                        |
| line: extra field inside `end` (`ip`)                                                                             | skipped                                                                        |
| line: `reason` on non-`GaveUp`                                                                                    | skipped                                                                        |
| line: `profile_id` = `alice@example.com`                                                                          | skipped (canonical UUID only)                                                  |
| line: `profile_id` uppercase UUID                                                                                 | skipped                                                                        |
| line: negative / string bytes                                                                                     | skipped                                                                        |
| line: nested unknown object `{"x":{"ip":…}}`                                                                      | skipped                                                                        |
| line: `"IP"` (case variant key)                                                                                   | skipped                                                                        |
| line 4097 bytes / 4096 bytes (padding)                                                                            | skipped / kept                                                                 |
| line with trailing `\r`                                                                                           | kept (serde whitespace)                                                        |
| line with NUL byte                                                                                                | skipped                                                                        |
| line `[`×3000 (recursion)                                                                                         | skipped, no stack overflow                                                     |
| first-line version shapes                                                                                         | F1 table                                                                       |
| new log lines (`history_*`, `interface_read_failed`, `history_session`, `history_worker_gone`, `app_terminating`) | kinds, counts, errno, `profile_id` only; no IP, path, server                   |
| `make security`                                                                                                   | passed (gitleaks, audit, deny, osv, semgrep)                                   |

`unsafe` review (`platform/ifstats.rs`): every block has a `SAFETY:` comment; list freed once by
the drop guard on every path (early return happens before the guard exists, with nothing to free);
null checks on `ifa_name`, `ifa_addr`, `ifa_data`; sockaddr and `if_data` copied with
`read_unaligned`; `#[allow(unsafe_code)]` only on the two items; every other module keeps
`#[forbid(unsafe_code)]` (lib.rs, platform/mod.rs). No finding.

`UserStepMsg` (G-construction): private field, `record` the only constructor, `compile_fail`
doctest; `Copy`/`Clone` lets a recorded message be re-sent, which the plan accepts (tracker
`User(_)` idempotent). Not a security guard; no finding.

## Notes (non-blocking)

- N1 accept: `Tracker`/`Session` and `traffic::IfEntry` derive `Debug` that prints the assigned IP,
  unlike `ReadRequest`, `HistoryJob` and `TunnelState`, which hide it. No log or error path formats
  them today (`Controller` is not `Debug`). Defer to any task that logs them; flag: privacy.
- N2 accept: a directory (or other non-removable entry) planted at `.history.jsonl.tmp` makes every
  save fail (`history_save_failed`), including `Clear History`; needs a same-uid process, out of
  the threat model (G3's line).
- N3 accept: a v1 file left at a wider mode by someone else stays so until the next write (`Prune`
  writes only when something changed); every file the Agent writes is 0600.

## Commands run

| command                                                                                                               | exit |
| --------------------------------------------------------------------------------------------------------------------- | ---- |
| `git fetch origin`                                                                                                    | 0    |
| `git diff origin/dev...HEAD` (stat and files)                                                                         | 0    |
| `make x CMD="cargo test -p agent --test zz_probe_027_sec -- --nocapture --test-threads=1"` (temporary probe, deleted) | 0    |
| `make security`                                                                                                       | 0    |
| `node scripts/claims-scan.mjs`                                                                                        | 0    |
