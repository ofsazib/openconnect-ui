verdict: FAIL
mode: plan
pass_sha: c65ea966b3607b802631a8bbdd02f9bcba727ebb

# 003 — plan review, round 1

Scope: the task doc, `003-log-plan.md`, the `spec_refs` sections (interface spec §F8 and Architecture, tech spec §4/§6, app.md _Logging_/_Secrets_/_Security_), and general.md _Claims and guards_. Run: quick. No source, tests, make targets or probes, per _Plan review_. 4.0/4.1/4.2: not run (plan mode).

## Deviations (accept / reject)

| #             | Deviation                                                                                  | Ruling | Why                                                                                                                                                                                                                                                                         |
| ------------- | ------------------------------------------------------------------------------------------ | ------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D1            | core allow-list +4 crates (`secrecy`, `tracing`, `tracing-subscriber`, `tracing-appender`) | accept | §2 puts logging and redact in `ocui-core`; all four are pure Rust with no OS binding or runtime, so architecture.md:17 ("no OS crates") still holds. T29 enforces the closed list. No doc lists core's deps, so the lib.rs docstring and Cargo description rows are enough. |
| D2            | `agent_log_dir(home)` takes an argument                                                    | accept | §4c says "Core gets paths". Rows for §2 and AC8 are there.                                                                                                                                                                                                                  |
| D3            | UTC file dates                                                                             | accept | No tz dependency; KL4 states it. Doc fix rows don't cover every site (F4).                                                                                                                                                                                                  |
| D4            | The cap reserves room for the `log file full` line                                         | accept | Keeps AC3's "never grows past 10 MiB" true. Doc fix rows miss §13 (F4).                                                                                                                                                                                                     |
| D5            | `Redacted::new` in place of a public tuple field                                           | accept | A private field is what makes "no way to print the value" true by construction. §8b row is there.                                                                                                                                                                           |
| D6            | Existing agent-spawning tests set HOME to a temp dir                                       | accept | Stops tests writing to the real `~/Library/Logs`. **No Doc fixes row** (F4).                                                                                                                                                                                                |
| D7 (unlisted) | Own `RollingFile` in place of `tracing-appender`'s rolling appender                        | accept | The plan's reasons for 0600 and the cap hold. But task doc §2:30 says "daily-rolling file appender (`tracing-appender`)" and has no Doc fixes row (F4).                                                                                                                     |

## Findings (most severe first)

### F1 — §8b "error chain" shape has no test row

- Where: plan Test table T15 / Guards G1 threat line. The task doc §8b threat model lists "an error chain"; G1 and T15 cover only an error's own `Display` (`#[error("auth failed for {0:?}")]`).
- What's wrong: a secret can reach a log through `source()`, i.e. an outer error whose `#[source]` inner error holds or formats a `SecretString`, logged with `error = ?outer` (derived Debug prints the source), or through a walk of the `Display` chain. No row and no refusal shape cover it (checklist items 1 and 4).
- Fixed looks like: T15 gets the shapes `info!(error = ?outer)`, `info!(error = %outer)` and a `std::iter::successors(Some(&outer as &dyn Error), |e| e.source())` walk that logs each `%e`, where `outer` is a test-defined `#[derive(Debug, thiserror::Error)] #[error("connect failed")] Outer(#[source] Inner)` and `Inner(SecretString)` uses `#[error("auth failed for {0:?}")]`. Green: neither planted value appears and `[REDACTED]` is present. T18 gets the same shapes for the file.
- Class: refused shapes of G1.

| shape                                          | in plan?   |
| ---------------------------------------------- | ---------- |
| field `?secret`                                | yes (T15)  |
| error `%err` built from secret                 | yes (T15)  |
| `?outer` with `#[source]` holding secret       | **no**     |
| `%e` over a `source()` chain                   | **no**     |
| `{:#?}` of an error enum with a secret variant | **no**     |
| panic message of a struct                      | yes (T15b) |

### F2 — Agent home kinds: not a closed list, contradictory, untested

- Where: plan rows `agent platform::home_dir` / `log_sink(home: Option<PathBuf>)` (l.22–23) vs Known limit 11 (l.176).
- What's wrong: `log_sink(None) → Sink::Stderr` gives `SinkOutcome::Stderr`, which has no warning. KL11 says "unset or relative → stderr fallback with one warning". Only one of these can be true. The kinds of `$HOME` (unset, empty, relative, absolute) aren't listed with what each yields, and no Test table row covers them (checklist item 2, plus item 4 for KL11's claim).
- Fixed looks like: the plan lists `home_dir()` kinds as a closed list (unset → None, `""` → None, relative → None, absolute → Some) and says whether `None` warns. Either add `SinkOutcome::Fallback(DirProblem::NoHome)` with one `log_dir_unusable reason=NoHome` warning, or reword KL11 to "stderr, no warning". Add tests: a `home_dir` unit table and an I-row spawning `agent` with `HOME` removed and with `HOME=rel/dir` → no file anywhere under cwd, plus stderr as stated.
- Class: classification of the sink input.

| shape                          | in plan? |
| ------------------------------ | -------- |
| HOME absolute                  | yes (I1) |
| HOME unset                     | no row   |
| HOME empty                     | no row   |
| HOME relative                  | no row   |
| HOME absolute, Library missing | yes (T1) |

### F3 — [wording] `capture_logs()` captures only the current thread: limit not stated

- Where: plan l.20 (`thread-local fmt subscriber`) and Known limits.
- What's wrong: with `set_default`, events from other threads (tokio workers, spawned threads, which tasks 004+ will use) aren't captured. A later "planted value never appears" test then passes without proving anything. This is not written as a known limit (item 5).
- Fix: add Known limit 14 to plan Known limits, and through the existing §8 Known-limits Doc fixes row: `14. \`capture_logs()\` records only events emitted on the calling thread while its guard lives; a test asserting absence must also assert a positive control line from the same code path is present.`The same sentence goes into the`capture_logs`docstring. T32 gets: an event from a spawned thread is not in`text()` (documents the limit).

### F4 — [wording] Doc fixes rows incomplete (D3, D4, D6, D7)

Self-review item 7 marked these pass. They fail. Exact rows to add or replace in the plan's Doc fixes table, file `docs/03-backlog/tasks/p01-mvp/003-rolling-log-files-with-secrets-redacted-by-type.md`:

- §2 l.29–30: `` `tracing-subscriber` with a daily-rolling file appender (`tracing-appender`), keep the last 7 files `` → `` `tracing-subscriber` with `tracing-appender`'s non-blocking worker and the crate's own daily (UTC) rolling file writer, keep the last 7 files ``
- §2 l.30–31 cap: ``(past it, the day's further lines are dropped after one `log file full` line)`` → ``(lines stop once one more line plus the 14-byte `log file full` line would pass it; that line is written once, then the day's further lines are dropped)``
- §6 AC1 l.75: `` `~/Library/Logs/dev.ofsazib.openconnect-ui/agent.log.<YYYY-MM-DD>` `` → `` `~/Library/Logs/dev.ofsazib.openconnect-ui/agent.log.<YYYY-MM-DD, UTC>` `` (the plan's combined row gives old text `agent.log.<date>`, which doesn't match AC1)
- §6 AC3 l.79: `Files roll daily;` → `Files roll daily at 00:00 UTC;`
- §11 l.144: `has today's file with mode` → `has the file for today's UTC date with mode`
- §13 l.165: `` Given a writer at 10 MiB, then the next line is `log file full` `` → `` Given a writer whose next line would take the file past 10 MiB minus 14 bytes, then that line is replaced by `log file full` ``
- §9b, new bullet after l.133: `- Existing tests that spawn the Agent (agent \`tests/ping_helper_cli.rs\`, \`tests/tray_quit.rs\`, helper \`tests/agent_e2e.rs\`) set \`HOME\` to a temp dir, so no test writes to the real \`~/Library/Logs\`; their stderr assertions are unchanged.`
- README row (plan l.198): `agent.log.<YYYY-MM-DD>` → `agent.log.<YYYY-MM-DD, UTC>`

### F5 — [wording] Test rows without red/green assertions; AC7 N/A reason

- What's wrong: item 4 wants red and green assertions per row. T8, T10, T25 and T26 are names only. AC7 "once in main" is marked N/A as "verified by reading", which isn't evidence.
- Fix (plan Test table):
  - T8 → `T8 … : file at cap-14 holding the marker on disk; new writer same day writes 1 line → len unchanged, exactly one \`log file full\` in the file. Red: a second marker or a growing file`
  - T10 → `T10 … (cap 100): first line of 200 bytes → file == \`log file full\\n\`; next short line dropped. Red: any byte of the long line in the file`
  - T25 → `T25 … : today's name is a symlink to a temp target / a dir; write 3 lines → target bytes and dir entries unchanged, no new file. Red: target changed`
  - T26: add `Red: \`write\` returns Err or panics`
  - AC7 once-in-main → `by construction: G6 makes any second \`init\` return Err (T19); I1 and I2 show \`main\`'s one call takes effect | planned`

### F6 — [wording] Flush-on-exit siblings not listed

- What's wrong: the `LogHandle` guard flushes only when `main` returns. Item 6 wants the other exit paths listed: `std::process::exit`, the Helper's SIGTERM path, a panic under `panic = "abort"`, clap's own exit. I6 (exit 1) and I2 (SIGTERM, stderr `listening`) would catch a lost line, but the plan doesn't state it.
- Fix: add Siblings rows: `| every exit path of both \`main\`s (return, \`std::process::exit\`, Helper SIGTERM, clap parse error) | must drop \`LogHandle\` first or lose queued lines | covered: exit codes returned as \`ExitCode\` from \`main\`, no \`process::exit\` after \`init\`; clap exits before \`init\` | I6 (exit 1), I2 (SIGTERM), I3 |`and`| panic with \`panic = "abort"\` | queued lines lost | not covered | Known limit 2 (extend: "or the process aborts on panic") |`

## Checklist

| item                           | result                                                                                                      |
| ------------------------------ | ----------------------------------------------------------------------------------------------------------- |
| 1 Threat model, refusal shapes | FAIL: F1 (error chain). G1–G6 otherwise have invariant, allow-list, default branch, exact refusal, no regex |
| 2 Kinds                        | FAIL: F2 (HOME kinds). Levels, dir file types and prune names are closed lists                              |
| 3 Locks                        | N/A: no lock beyond the appender channel, the init `AtomicBool` and the test `Mutex`                        |
| 4 AC → rows                    | FAIL: F1, F2, F5                                                                                            |
| 5 Known limits                 | FAIL ([wording]): F3, plus the KL11 contradiction in F2                                                     |
| 6 Siblings                     | FAIL ([wording]): F6                                                                                        |
| 7 Doc fixes                    | FAIL ([wording]): F4                                                                                        |
| 8 Outbound                     | N/A: no outbound call or job                                                                                |
| 9 Stale text                   | pass                                                                                                        |

## Notes (non-blocking)

- accept: `/Library/Logs` on this host is `root:wheel 0755`, so only root can create the Helper dir. Hardlinks or files planted in the Helper dir before the first run need root, so the lack of owner and `nlink` checks on the root path isn't a finding. Flag (guard): if a later task changes the Helper dir parent, re-check this.
- accept: `ocui_core::logging` is `#[cfg(unix)]` (KL10). The interface spec's "core unit-tested on any OS" in practice means macOS/Linux CI.
- defer to the build review: `std::env::home_dir` deprecation lint depends on the toolchain version (un-deprecated in 1.86). Check clippy `-D warnings` on the pinned toolchain.

## Commands run

| command                                                                 | exit            |
| ----------------------------------------------------------------------- | --------------- |
| `git fetch origin`                                                      | 0               |
| `git log --oneline -3`                                                  | 0               |
| `git status --short`                                                    | 0               |
| `git rev-parse HEAD` / `git log -1 -- <plan>`                           | 0               |
| `git check-ignore -v <log>`                                             | 1 (not ignored) |
| `ls -ld /Library/Logs` (host fact for the Helper dir threat; read-only) | 0               |
