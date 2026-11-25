---
task: 003
title: [Desktop] Rolling log files with secrets redacted by type
type: Story
priority: P1
status: Changes Requested
epic: MVP: menu bar, Profiles, Keychain, connect and auto-reconnect
parent:
depends_on: [000.01]
spec_refs: [docs/00-requirements/01-interface-specs/openconnect-ui-requirements-v1.md, docs/01-technical-specs/01-architecture/openconnect-ui-technical-specification-v01.md] # spec §F8, §Architecture (secrets path); tech §4 Data, §6 Invariants; architecture.md _Data_; app.md _Logging_, _Secrets_
adr_refs: [0001]
fr_refs: [FR-LOG-001]
security_sensitive: true # secrets handling: the redaction types and the log sink every later secret path relies on
data_loss: false
estimate: 3
created: 2026-11-25
---

# 003 — [Desktop] Rolling log files with secrets redacted by type

## 1. Objective

Give the Agent and the Helper rolling log files with `tracing` levels, and the types that keep
secrets and personal data out of them, so every later task (Keychain, connect, Session cookie)
logs through one sink that can't print a secret by accident.

## 2. Scope

- `ocui-core::logging`: one setup function used by both binaries — `tracing-subscriber` with `tracing-appender`'s non-blocking worker and the crate's own daily (UTC) rolling file writer, keep the last 7 files, 10 MiB cap per file
  (lines stop once one more line plus the 14-byte `log file full` line would pass it; that line is written once, then the day's further lines are dropped), plain text,
  structured fields.
- Locations: Agent → `~/Library/Logs/dev.ofsazib.openconnect-ui/agent.log.<YYYY-MM-DD, UTC>` (dir 0700,
  files 0600). Helper as root → `/Library/Logs/dev.ofsazib.openconnect-ui/helper.log.<YYYY-MM-DD, UTC>`
  (dir root:wheel 0755, files 0644); Helper not root (dev, tests) → stderr only.
- `--log-level <trace|debug|info|warn|error>` on both binaries (clap, default `info`); no
  environment-variable override (`RUST_LOG` is ignored).
- `ocui-core::redact`: re-export `secrecy::SecretString`/`SecretBox`, and `Redacted<T>` whose
  `Debug` and `Display` print `[redacted]` (for personal data in log fields).
- A shared test helper `capture_logs()` (dev-dependency of every crate) that records events at
  every level, so a test can assert a planted value never appears.
- `ocui-core::logging::agent_log_dir(home)` — the path "View logs" opens (the Agent's `platform::home_var()` classified by `classify_home` supplies `home`: `$HOME` when absolute) (the menu item is 009).

## 3. Out of Scope

- The "View logs" menu item (009).
- Redacting openconnect's own output (the parser, 007, decides what of it is logged).
- Log shipping, crash reports, telemetry (none, by spec).
- Profile field types' redacted `Debug` (001 owns them).

## 4c. Technical Requirements — Desktop

- Design reference: none; no window or menu.
- Menus / windows: [N/A]
- Platform code: home directory lookup for the Agent's log dir; `geteuid` to choose the Helper's
  sink; both in each binary's `platform/` module. Core gets paths.
- Threads: the file writer is non-blocking (`tracing-appender` worker thread); its guard is held
  in `main` so lines flush on exit. The UI thread never writes to disk directly.
- Stored data: the log files above, with their modes. No secrets or personal data: secrets are
  `SecretString` (Debug prints `[REDACTED]`), personal data is logged only as `Redacted<T>` or
  not at all; ids (Profile id, request id) are logged as-is.
- Processes and IPC: [N/A — no new message]
- OS states: app killed → at most the last unflushed lines lost; date change → new file; disk
  full → write errors dropped silently by the appender, the app keeps running.
- Accessibility: [N/A]

## 5. Functional Requirements

- FR-LOG-001 — file and redaction part: rolling log file, secrets redacted, `tracing` levels. The
  "View logs opens it" part is 009 (this task provides the path).

## 6. Acceptance Criteria

- Agent events at or above the level go to
  `~/Library/Logs/dev.ofsazib.openconnect-ui/agent.log.<YYYY-MM-DD, UTC>`, dir 0700, file 0600
  (FR-LOG-001).
- The Helper running as root writes to `/Library/Logs/dev.ofsazib.openconnect-ui/helper.log.<YYYY-MM-DD, UTC>`
  (dir root:wheel 0755, file 0644); not as root, it writes to stderr only (FR-LOG-001).
- Files roll daily at 00:00 UTC; at most 7 files per binary remain; a file never grows past 10 MiB, and the
  first dropped line of a day is replaced by one `log file full` line (FR-LOG-001).
- `--log-level` accepts exactly trace, debug, info, warn, error (default info); any other value
  exits 2 before anything starts; `RUST_LOG` has no effect (FR-LOG-001).
- A `SecretString` logged as a field, in `Debug`, in `Display` of an error, or inside a struct's
  `Debug`, appears as `[REDACTED]`; a `Redacted<T>` appears as `[redacted]` (by construction: the
  types have no way to print their value) (FR-LOG-001).
- With `capture_logs()`, a test that logs a struct holding a planted secret and a planted
  username at every level finds neither string in the captured output or in the written file
  (FR-LOG-001).
- Both binaries set up logging once, in `main`; a second setup call returns an error, not a panic.
- `agent_log_dir(home)` returns `<home>/Library/Logs/dev.ofsazib.openconnect-ui` (tested).

## 8. Edge Cases

- Log dir missing → created with the stated mode; exists with a wider mode → narrowed (Agent's
  own dir); exists as a symlink or non-directory → logging falls back to stderr with one
  warning, the app keeps running.
- 8 days of files present → the oldest is removed on roll, only files matching
  `<binary>.log.<date>` are ever removed.
- Lines are written while the file stays at or under 10 MiB minus the 14-byte `log file full` line; the first line that doesn't fit is replaced by that line (the file then ends at or under 10 MiB), then nothing until the next UTC day.
- Clock set backwards → appends to the existing file for that date.
- Known limits:
  1. Redaction is by type: a secret held in a plain `String` by mistake is not redacted. The
     standards require `SecretString` for secrets and the review checks it; the
     `capture_logs()` tests cover the paths that exist.
  2. Lines buffered when the process is killed with SIGKILL can be lost.
  3. Helper logs are world-readable (0644) by design: they carry no secrets or personal data.
  4. The `<date>` in file names is the UTC date; files roll at 00:00 UTC, not local midnight.
  5. The queue is lossy: with the worker stalled, lines past `LINE_BUFFER` (10 000) queued lines are dropped without a marker.
  6. Only the last component of the log dir is checked for a symlink; parent components (`~/Library/Logs`) are followed. The dated file is checked with `lstat` then opened: a same-user swap between the two is not covered (the Agent dir is `0700`, the Helper dir root-owned `0755`).
  7. The byte cap is counted by the writing process; two processes appending to the same day's file can together pass it.
  8. `log`-crate records (from `winit`, `tray-icon`) are not forwarded to the file.
  9. A failed open or write (disk full, permissions) drops that line silently, by design (§4c).
  10. `ocui_core::logging` is `#[cfg(unix)]` (modes through `std::os::unix`).
  11. The Agent's log dir comes from `$HOME` (not the passwd entry); unset, empty or relative → `Sink::Unusable(NoHome)`: stderr with one `log_dir_unusable reason=NoHome` warning (T34–T36, I7).
  12. The claim that `tracing-appender`'s own `max_log_files` prunes by prefix is from reading 0.2.x and is unverified; the custom writer is needed for the `0600` mode and the cap regardless.
  13. Panic text goes to stderr through the default hook, not to the log file; only the types keep secrets out of it.
  14. `capture_logs()` records only events emitted on the calling thread while its guard lives; a test asserting absence must also assert a positive control line from the same code path is present.
  15. A hard link at today's file name is followed: its target gets the log lines and is chmodded to the file mode. Only someone who can already write the log dir can plant one (Agent dir: the user's own 0700; Helper dir: root's, under root:wheel 0755 `/Library/Logs`). Re-check if the Helper's log dir parent changes. Possible hardening: `O_NOFOLLOW` plus a one-link, own-uid check on the opened file.
  16. The Agent doesn't check its log dir's owner: a root-owned dir left by `sudo agent` makes every open fail with no warning (follow-up task needed).

## 8b. Hostile shapes

- Guard: the redaction types. Threat model: a secret or personal value reaching a log file,
  error message or panic text through a field, `Debug`, `Display`, `{:?}` of a containing
  struct, or an error chain; it does not cover a secret stored in a plain `String` (Known
  limit 1). Allow-list: values logged are ids, enums, counts, durations and `Redacted<T>`;
  `SecretString` prints `[REDACTED]`.
- Refused shapes, each a §13 test: `tracing::info!(password = ?secret)`, `%secret` (doesn't
  compile — `SecretString` has no `Display`), `{:?}` of a struct with a secret field, an error
  whose message is built from a secret, `Redacted::new(username)` with `?`, `%` and `{:#?}`, a panic
  message formatting a struct with a secret.
- Log rotation delete list: removes only `agent.log.<date>` / `helper.log.<date>` files in its
  own dir; a planted `important.txt` or `agent.log.notadate` survives.
- Log dir planted as a symlink to `/etc` or another user's dir → not followed (fallback to stderr).

## 9. Dependencies

- 000.01 (both binaries' `main`, clap CLIs, `ocui-core`).

## 9b. Interactions with merged work

- The current `tracing-subscriber` stderr setup in both `main.rs` files is replaced by the shared
  setup; the Helper's existing tests that assert on stderr text still pass (Helper not root →
  stderr).
- Hidden-flag list in app.md is unchanged: `--log-level` is a normal flag, documented in README.
- New crates (`tracing-appender`, `secrecy`) must pass `make security` (MIT/Apache).
- Existing tests that spawn the Agent (agent `tests/ping_helper_cli.rs`, `tests/tray_quit.rs`, helper `tests/agent_e2e.rs`) set `HOME` to a temp dir, so no test writes to the real `~/Library/Logs`; their stderr assertions are unchanged.

## 10. Implementation Notes (optional)

- Non-binding: the implementer may choose another shape that meets the ACs.
- `tracing_appender::rolling::Builder` with `Rotation::DAILY` and `max_log_files(7)`; the 10 MiB
  cap as a small `MakeWriter` wrapper that counts bytes per day.

## 11. QA Notes

- Run the Agent, check `~/Library/Logs/dev.ofsazib.openconnect-ui/` has the file for today's UTC date with mode
  0600; run with `--log-level debug` and see more lines.
- After 002 is installed: `/Library/Logs/dev.ofsazib.openconnect-ui/helper.log.<YYYY-MM-DD, UTC>` exists,
  root-owned.
- Search today's logs for your VPN username and server: no hits.

## 12. Story Points / Estimate

- 3

## 13. Testing Requirements

### Desktop

- [ ] Given a temp log dir, when the Agent setup runs and logs at info, then
      `agent.log.<today>` exists with mode 0600 in a 0700 dir and holds the line.
- [ ] Given `--log-level warn`, then info lines are absent; given `RUST_LOG=trace`, then nothing
      changes.
- [ ] Given `--log-level` values `INFO`, `verbose`, empty → exit 2.
- [ ] Given 9 dated files and a planted `important.txt` and `agent.log.notadate`, when rolling,
      then 7 dated files remain and the planted files survive.
- [ ] Given a writer whose next line would take the file past 10 MiB minus 14 bytes, then that line is replaced by `log file full` and later lines that day are
      dropped (test with a small cap injected).
- [ ] Given each refused shape in §8b, then the captured output and the file contain neither
      the planted secret nor the planted username (`capture_logs()` table test).
- [ ] Given the log dir path is a symlink / a file, then logging falls back to stderr with one
      warning and the app starts.
- [ ] Given the Helper not running as root, then it logs to stderr and creates no file.
- [ ] Given setup called twice, then the second returns an error.
- [ ] Core logic tested in `ocui-core` with temp dirs; Helper root path is a QA step.
- [ ] UI thread never writes to disk directly: the appender is non-blocking (test that a stalled writer doesn't block the logging call; past the 10 000-line bound, lines are dropped).

## 14. Spec Reference Summaries (Pre-fetched)

- §F8: rolling log file, secrets redacted, "View logs" opens it, `tracing` levels.
- architecture.md _Data_: Agent logs in `~/Library/Logs/<bundle id>/`, a root-owned log for the
  Helper; rolling, a few days kept; secrets redacted by type.
- app.md: logs to a rolling file, secrets redacted by type, not by string search; `tracing`
  everywhere with one subscriber in `main`; secrets as `secrecy::SecretString`, never in Debug,
  Display, logs, errors, panics, argv or env.
- AGENTS.md: no personal data in logs (ids only); secrets only in the Keychain.
