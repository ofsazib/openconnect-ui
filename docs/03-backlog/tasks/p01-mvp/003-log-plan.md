# 003 — development plan

run: quick · round 1 · mode: build · plan review: yes

## Architecture & Design

### Crates and modules

| Where | Item | What it is |
| --- | --- | --- |
| `crates/core/src/redact.rs` (new, `ocui_core::redact`) | `pub use secrecy::{SecretString, SecretBox, ExposeSecret}` | the secret types; `secrecy`'s `Debug` prints `SecretBox<str>([REDACTED])`; no `Display` impl exists |
| same | `pub struct Redacted<T>(T)` (private field), `Redacted::new(T)`, `impl<T> From<T>` | `Debug` (incl. `{:#?}`) and `Display` both write the literal `[redacted]` for every `T` (one generic impl, no branch on `T`); no accessor, no `Deref`, no `serde` impl, so the type holds no path that prints `T` |
| `crates/core/src/logging/mod.rs` (new, `ocui_core::logging`, `#[cfg(unix)]`) | `LogConfig { level: LogLevel, sink: Sink }`, `enum Sink { File(FileSpec), Stderr }`, `init(LogConfig) -> Result<LogHandle, LogError>`, `LogHandle { guard: WorkerGuard, outcome: SinkOutcome }`, `enum SinkOutcome { File, Stderr, Fallback(DirProblem) }`, `enum LogError { AlreadyInitialised }` | the one setup both `main`s call; `pub(crate) fn build(cfg, clock, stderr) -> (Dispatch, WorkerGuard, SinkOutcome)` is the test seam (fake clock, captured stderr) |
| `crates/core/src/logging/level.rs` | `enum LogLevel { Trace, Debug, Info, Warn, Error }` (default `Info`), `FromStr` accepting exactly `trace`, `debug`, `info`, `warn`, `error` (byte-equal, lower case), `Display`, `fn filter(self) -> LevelFilter` | parsed level; core has no clap |
| `crates/core/src/logging/spec.rs` | `FileSpec { dir, binary: Binary, dir_mode, file_mode, dir_owner: Option<(u32, u32)>, cap_bytes }`, `enum Binary { Agent, Helper }` (prefix `agent` / `helper`), `FileSpec::agent(home: &Path)`, `FileSpec::helper_root()`, `pub fn agent_log_dir(home: &Path) -> PathBuf`, `pub fn helper_log_dir() -> PathBuf`; consts `MAX_FILE_BYTES = 10 * 1024 * 1024`, `KEEP_FILES = 7`, `FULL_LINE = "log file full\n"`, `LINE_BUFFER = 10_000` | paths and modes; Agent `0o700`/`0o600`/owner `None`; Helper `0o755`/`0o644`/owner `Some((0, 0))` |
| `crates/core/src/logging/dir.rs` | `prepare_dir(&FileSpec) -> Result<(), DirProblem>`; `enum DirProblem { Symlink, NotADirectory, Io(io::ErrorKind) }` | `lstat` the last component: missing → `DirBuilder::recursive(true).mode(dir_mode)`, then `set_permissions(dir_mode)` (exact mode regardless of umask) and `chown` when `dir_owner` is `Some`; a real directory → narrow to `dir_mode` when wider (and `chown` when set); a symlink → `Symlink`; anything else (file, socket, fifo, device) → `NotADirectory`; an I/O error → `Io(kind)` |
| `crates/core/src/logging/date.rs` | `struct Date { y, m, d }`, `Date::from_system_time(SystemTime)` (UTC, days-from-civil), `Display` `YYYY-MM-DD`, `Date::parse_strict(&str) -> Option<Date>` (exactly `\d{4}-\d{2}-\d{2}` by byte checks, month 1..=12, day 1..=days_in_month incl. leap years) | no `time`/`chrono` dependency |
| `crates/core/src/logging/rolling.rs` | `trait Clock: Send + 'static { fn now(&self) -> SystemTime }`, `SystemClock`; `struct RollingFile<C: Clock>` implementing `io::Write` | per write: today's UTC date from the clock; a new date (forward or backward) → close, `lstat` the dated path (exists and not a regular file → the day is unusable, lines dropped), open `append + create + mode(file_mode)`, `set_permissions(file_mode)` on the open file, `size = metadata.len()`, `full = size + FULL_LINE.len() > cap`, then prune; a line is written iff `size + len + FULL_LINE.len() <= cap`; the first line that doesn't fit writes `FULL_LINE` once and sets `full`; later lines that day are dropped. Every open/write error is swallowed (`write` returns `Ok(buf.len())`), so a full disk can't stop the app |
| same | `fn prune(dir, binary, current: Date)` | delete list = regular files (by `symlink_metadata`) whose name is exactly `<prefix>.log.` + a `Date::parse_strict` date, excluding `current`; sorted by date descending; all but the first `KEEP_FILES - 1` removed. Everything else stays |
| `crates/test-support/` (new member, package `ocui-test-support`) | `pub fn capture_logs() -> Captured`; `Captured { _guard: DefaultGuard, buf: Arc<Mutex<Vec<u8>>> }`, `Captured::text() -> String` | thread-local `fmt` subscriber at `TRACE`, `with_ansi(false)`, same formatter as production; depends on `tracing`, `tracing-subscriber` only; a dev-dependency of `ocui-core`, `agent`, `helper` |
| `crates/agent/src/cli.rs` | `#[arg(long, default_value = "info", value_parser = log_level_parser())] log_level: LogLevel` | `PossibleValuesParser::new(["trace","debug","info","warn","error"]).try_map(str::parse::<LogLevel>)` (case-sensitive); any other value → clap error, exit 2 |
| `crates/agent/src/platform/macos.rs` | `pub fn home_dir() -> Option<PathBuf>` (`std::env::home_dir()`, `None` unless absolute) | the only home lookup |
| `crates/agent/src/lib.rs` | `pub fn log_sink(home: Option<PathBuf>) -> Sink` (home → `File(FileSpec::agent)`, none → `Stderr`), `pub fn log_startup(level)` | `main` order: `Cli::parse()` → `log_sink(platform::home_dir())` → `logging::init` → `log_startup` → existing body; the `LogHandle` lives in `main` until return |
| `crates/helper/src/cli.rs`, `crates/helper/src/platform/macos.rs`, `crates/helper/src/lib.rs`, `main.rs` | the same `--log-level`; `platform::is_root()` (`nix::unistd::geteuid().is_root()`); `pub fn log_sink(is_root: bool) -> Sink` (`true` → `File(FileSpec::helper_root())`, `false` → `Stderr`); `log_startup(level)` | same `main` order |

### Core vs platform

Core holds the level type, the paths (given `home`), the dir check, the rolling writer, the date
code and the subscriber setup; it uses `std::fs`/`std::os::unix` only, no OS crate. The binaries'
`platform/` modules hold the two OS lookups the task names: `home_dir()` (Agent) and `is_root()`
(Helper). `ocui-core`'s allowed normal dependencies become the closed list `serde`, `serde_json`,
`thiserror`, `secrecy`, `tracing`, `tracing-subscriber`, `tracing-appender` (pure-Rust, no OS
binding, no async runtime), enforced by `crates/core/tests/boundaries.rs`.

### Why our own rolling writer

`tracing-appender` is used for `non_blocking` only. Its `rolling` appender can't set file mode
`0600`, has no size cap, and its `max_log_files` pruning selects files by name prefix, not by a
parsed date (§8b requires `agent.log.notadate` to survive). `RollingFile` (above) does all four.
The `0600` and cap reasons hold on their own; the pruning one is from reading the crate source of
0.2.x and is re-checked at build time (Known limit 12).

### Threads

| Thread | Does |
| --- | --- |
| main | parse flags; `home_dir()` / `is_root()`; `init`: `lstat`, `mkdir`, `chmod`, `chown` of the dir (before the event loop or listener starts); holds `LogHandle` until `main` returns |
| `tracing-appender` worker (one per process) | every file open, write, rotation and prune; every stderr write of the stderr sink |
| any thread that logs (UI, tokio, Helper connection threads) | formats the line and enqueues it (`lossy(true)`, bound `LINE_BUFFER`); never waits on the worker |

### IPC

None. No new message.

### Formats

Plain text, `tracing_subscriber::fmt` default format (timestamp, level, target, fields),
`with_ansi(false)`, same for file and stderr; `RUST_LOG` is never read (no `EnvFilter`; the level
is `with_max_level(level.filter())`). The fallback warning is
`WARN ... event="log_dir_unusable" reason=Symlink|NotADirectory|Io(kind)` with no path (the Agent's
path holds the user name). `log_startup` logs `info event="started" binary=… version=…` and
`debug event="log_level" level=…`.

## Guards

| Guard | Mechanism | Invariant | Threat line | Closed allow-list (passes) | Default branch |
| --- | --- | --- | --- | --- | --- |
| G1 redaction types | by construction: `SecretString`/`SecretBox` from `secrecy` (no `Display`; `Debug` redacted); `Redacted<T>`'s only formatting impls write `[redacted]`; private field, no accessor | a value held in these types never reaches formatted output | protects: a field, `?`, `%` (doesn't compile for secrets), `{:#?}`, a containing struct's derived `Debug`, an error's `Display` built from the field, a panic message; does not cover a secret in a plain `String` (Known limit 1) or `expose_secret()` called at a log site | output of `[REDACTED]` (secrets), `[redacted]` (`Redacted<T>`) | `impl<T> Debug/Display for Redacted<T>` has no branch on `T`: a type defined in the test (`struct Planted(&'static str)` with a `Debug` that prints its value) still prints `[redacted]` (T17); a `SecretBox<PlantedZ>` of a test-defined `Zeroize` type prints `[REDACTED]` (T17) |
| G2 `--log-level` parser | clap `PossibleValuesParser` (case-sensitive) + `LogLevel::from_str` (byte-equal match) | only the five names start the binary | protects: a typo'd or env-chosen level; nothing is started on refusal | `trace`, `debug`, `info`, `warn`, `error` | any other string → `Err` → clap exit 2 (T12, T13, I3 with test-defined `"warning"`, `"Info"`, `"info "`, `"off"`, `""`, `"0"`) |
| G3 log-dir check | parsed by the OS: `symlink_metadata().file_type()` | logging writes only into a real directory at the expected path | protects: a symlinked or non-directory log dir (the `/etc` plant); does not cover a symlink in a parent component (Known limit 6) | `file_type().is_dir()` on the `lstat` result | symlink → `Symlink`; every other file type (incl. a Unix socket made in the test) → `NotADirectory`; stderr fallback, one warning (T23, T24, T24b) |
| G4 prune delete list | parsed name: exact prefix `<binary>.log.` + `Date::parse_strict` + `symlink_metadata().is_file()` | rotation removes only this binary's own dated files in its dir | protects: deletion of planted or foreign files | regular file named `<prefix>.log.YYYY-MM-DD` with a valid calendar date, not today's | everything else kept: `important.txt`, `agent.log.notadate`, `agent.log.2026-02-30`, `agent.log.2026-1-01`, `agent.log.2026-01-01.gz`, `xagent.log.2026-01-01`, `helper.log.<date>` in the Agent dir, a dir and a symlink with a dated name (T5) |
| G5 dated-file check | `symlink_metadata` before open | lines go only to a regular file | protects: a planted symlink/dir at today's file name; same-user race between `lstat` and `open` not covered (Known limit 6) | absent, or `is_file()` | anything else → that day's lines dropped, target untouched (T25) |
| G6 single init | `static INITIALISED: AtomicBool` claimed by `compare_exchange` before any file work | one subscriber per process | protects: a second setup replacing the sink | first call | every later call → `Err(LogError::AlreadyInitialised)`, nothing created (T19) |

## Test Table

Unit tests live in the module (`#[cfg(test)]`); `I*` rows are integration tests spawning the
binary with `HOME=<tempdir>`. Dates in core tests come from a fake clock.

| source | test | status |
| --- | --- | --- |
| AC1 Agent file, modes | T1 `core logging::tests::agent_file_sink_creates_0700_dir_and_0600_dated_file`: temp home without `Library/`; `build(FileSpec::agent(home), fake clock 2026-11-25)`; `info!`; drop guard. Green: dir `home/Library/Logs/dev.ofsazib.openconnect-ui` mode `0o700`, file `agent.log.2026-11-25` mode `0o600`, content holds the line. Red: no file / wrong mode | planned |
| AC1 end to end | I1 `agent tests/logging_cli.rs::agent_writes_info_lines_to_its_dated_file`: `agent --ping-helper --socket <tmp>/absent.sock`, `HOME=tmp`. Green: exactly one entry matching `agent.log.\d{4}-\d{2}-\d{2}` (checked with `Date::parse_strict`), `0o600`, dir `0o700`, holds `started`; the file holds neither the tmp path nor `HOME`'s last component. Red: no file | planned |
| AC2 Helper root spec | T2 `core logging::spec::tests::helper_root_spec`: `FileSpec::helper_root()` → dir `/Library/Logs/dev.ofsazib.openconnect-ui`, prefix `helper`, `0o755`, `0o644`, owner `Some((0, 0))`, cap `10 * 1024 * 1024` | planned |
| AC2 Helper modes | T2b `core logging::tests::helper_spec_in_tempdir_creates_0755_dir_and_0644_file` (owner `None`: chown needs root) | planned |
| AC2 Helper as root, real path | QA step (§11, §13 "Helper root path is a QA step") | N/A — needs root; §13 makes it a QA step |
| AC2 not root → stderr | T3 `helper lib::tests::log_sink_is_stderr_unless_root`: `log_sink(false) == Stderr`, `log_sink(true) == File(helper_root)` | planned |
| AC2 / §13 Helper not root, no file | I2 `helper tests/logging.rs::helper_not_root_logs_to_stderr_and_creates_no_file`: helper with `HOME=tmp`, cwd `tmp`, socket in a second temp dir; SIGTERM. Green: stderr holds `listening`; `tmp` is empty | planned |
| AC3 daily roll | T4 `core rolling::tests::new_utc_date_opens_new_file`: clock D1, write, clock D2, write → two files, each with its line | planned |
| AC3 / §13 / §8b prune | T5 `core rolling::tests::prune_keeps_seven_dated_files_and_every_planted_file`: 9 dated files + the G4 planted list; roll → the 7 newest dated (6 old + today) remain; every planted entry remains, byte-identical | planned |
| §8 8 days present | T6 `core rolling::tests::eighth_file_removes_only_the_oldest`: 7 dated files, roll to an 8th day → oldest gone, other 6 + new remain | planned |
| AC3 / §8 / §13 cap boundary | T7 `core rolling::tests::cap_boundary_writes_full_line_once` (cap 100): line bringing size to exactly `100 - 14` accepted; next line → file ends with `log file full\n`, `len == 100`; 3 more lines → `len == 100`; next day → new file accepts a line | planned |
| AC3 cap, restart same day | T8 `core rolling::tests::reopening_a_full_file_writes_no_second_marker` | planned |
| AC3 cap, oversize first line | T10 `core rolling::tests::line_larger_than_cap_is_replaced_by_full_line` | planned |
| §8 clock backwards | T9 `core rolling::tests::clock_backwards_appends_to_that_dates_file`: D1 line, D2 line, back to D1 → D1 file holds both D1 lines in order, D2 file unchanged; prune never removes the current date's file | planned |
| date code round trip | T9b `core date::tests::proptest_round_trip` (days 0..=200 000 → `Display` → `parse_strict` → same) + table: `2024-02-29` ok, `2023-02-29`, `2026-13-01`, `2026-00-10`, `2026-1-01`, `+2026-01-01`, `2026-01-01x` refused | planned |
| AC4 level table | T14 `core logging::tests::level_filter_table`: each configured level × each event level (25) → line present iff event ≥ level | planned |
| AC4 parser | T11 `core level::tests::from_str_accepts_exactly_five_names`; T12 `agent cli::tests::log_level_values`; T13 `helper cli::tests::log_level_values`: the five accepted, default `Info`; refused `INFO`, `Info`, `verbose`, `warning`, `info `, `off`, `0`, `` | planned |
| AC4 / §13 exit 2, nothing started | I3 `agent tests/logging_cli.rs::bad_log_level_exits_2_and_creates_nothing` for `INFO`, `verbose`, ``; `HOME=tmp` empty after; helper same in I3b `helper tests/logging.rs` (no socket bound) | planned |
| AC4 / §13 `RUST_LOG` | I4 `agent tests/logging_cli.rs::rust_log_has_no_effect`: `RUST_LOG=trace`, default level → file holds `started`, lacks `log_level` (debug); `RUST_LOG=trace --log-level warn` → no `started` line; `--log-level debug` → `log_level` present (red/green control) | planned |
| AC4 helper levels | I5 `helper tests/logging.rs::helper_level_and_rust_log`: `RUST_LOG=trace` → stderr lacks `log_level`; `--log-level debug` → has it | planned |
| AC5 / §8b / §13 shapes | T15 `core redact::tests::refused_shapes_table` with `capture_logs()`, each at trace, debug, info, warn, error: `info!(password = ?secret)`; `info!("{:?}", creds)`; `info!(creds = ?creds)`; `info!(error = %err)` where `#[error("auth failed for {0:?}")] Err(SecretString)`; `info!(user = ?Redacted::new(u))`, `%Redacted::new(u)`, `"{:#?}"`; `creds` = test struct `{ user: Redacted<String>, password: SecretString }` with derived `Debug`. Green: no `PLANTED-SECRET-7f3a` / `planted.user@example.test` in text; `[REDACTED]` / `[redacted]` present per shape | planned |
| §8b panic shape | T15b `core redact::tests::panic_message_of_struct_with_secret`: `catch_unwind(\|\| panic!("{creds:?}"))` → payload lacks both planted values, holds `[REDACTED]` | planned |
| §8b `%secret` doesn't compile | T16 doctests on `redact`: ` ```compile_fail ` `tracing::info!(password = %secret)` and its compiling twin ` ``` ` `tracing::info!(password = ?secret)` | planned |
| G1 default branch | T17 `core redact::tests::unknown_types_are_redacted`: `Redacted<Planted>`, `SecretBox<PlantedZ>` | planned |
| AC6 file | T18 `core logging::tests::refused_shapes_never_reach_the_file`: the T15 table at all 5 levels through `build(File, TRACE)`, flush, read → neither planted value | planned |
| AC7 twice | T19 `core tests/logging_init.rs::second_init_returns_already_initialised`: first `init` (file in temp A) `Ok`; second (temp B) `Err(AlreadyInitialised)`; temp B has no `Library` | planned |
| AC7 once in main | read check: one `logging::init` call per `main.rs` (review) | N/A — structural, verified by reading the two `main.rs` files |
| AC8 | T20 `core spec::tests::agent_log_dir_is_under_library_logs`: `/Users/x` → `/Users/x/Library/Logs/dev.ofsazib.openconnect-ui`; `helper_log_dir()` → `/Library/Logs/dev.ofsazib.openconnect-ui` | planned |
| §8 dir missing | T1 (no `Library/`) | planned |
| §8 dir wider | T22 `core dir::tests::existing_dir_with_wider_mode_is_narrowed` (`0o755` → `0o700`; Helper spec `0o777` → `0o755`) | planned |
| §8 / §8b / §13 symlink | T23 `core logging::tests::symlinked_dir_falls_back_to_stderr_once`: dir → symlink to another temp dir. Green: outcome `Fallback(Symlink)`; captured stderr holds exactly one `log_dir_unusable` line, no path; target dir has no entries; later lines go to stderr | planned |
| §8 / §13 non-directory | T24 same with a regular file (`NotADirectory`), T24b with a Unix socket bound in the test | planned |
| §8 / §13 app starts | I6 `agent tests/logging_cli.rs::file_in_place_of_log_dir_falls_back_and_runs`: `HOME/Library/Logs/dev.ofsazib.openconnect-ui` a file → exit 1 (ping, no Helper), stderr holds one `log_dir_unusable` and the `agent: cannot reach the Helper` line; the file unchanged | planned |
| G5 dated file planted | T25 `core rolling::tests::planted_symlink_or_dir_at_todays_name_is_not_written` | planned |
| §4c disk full | T26 `core rolling::tests::write_errors_are_swallowed`: inner writer returning `Err` → `write` returns `Ok(len)`, no panic | planned |
| §13 UI thread / non-blocking | T28 `core logging::tests::stalled_writer_never_blocks_the_caller`: writer blocked on a channel; logging thread emits `LINE_BUFFER + 100` lines and signals done; `recv_timeout(5 s)` gets done while the writer is still held; then release | planned |
| Concurrency | T27 `core logging::tests::two_threads_overlapping_write_whole_lines`: `Barrier(2)`, 200 lines each through the file sink → 400 lines, each parses as one event (`thread=A n=` / `thread=B n=`), none split | planned |
| §9b Helper stderr tests | existing `helper tests/hostile.rs`, `lifecycle.rs`, `round_trip.rs` pass unchanged (Helper not root → stderr) | planned |
| §9b Agent tests use temp HOME | existing `ping_helper_cli.rs`, `tray_quit.rs`, `helper tests/agent_e2e.rs` set `HOME=tmp` and pass (stderr assertions unchanged) | planned |
| §9b new crates' licences | `make x CMD="cargo deny check licenses bans sources"` probe; `secrecy`, `zeroize`, `tracing-appender`, `crossbeam-channel` and their deps MIT/Apache | planned |
| §9b hidden flags unchanged | `--log-level` not `hide`; README documents it | planned |
| boundaries | T29 `core tests/boundaries.rs::core_has_no_os_or_runtime_dependency` (new closed list); T30 `test_support_is_only_a_dev_dependency` (never a normal/build dep of core, agent, helper; is a dev dep of all three); T31 `test_support_depends_only_on_tracing` | planned |
| capture_logs helper | T32 `test-support lib::tests::captures_every_level`: one event per level → 5 lines | planned |
| AGENTS.md no personal data in logs | T33 `agent lib::tests::startup_lines_carry_no_path` and helper twin, with `capture_logs()`: `log_startup` lines hold no `/` path | planned |
| §13 hostile shapes through the full app | N/A — no Agent path holds a secret yet (004+); the Helper's existing `hostile.rs` `SECRET-MARKER-123` test covers its stderr sink | N/A — no secret path exists in either binary yet |
| general.md roles, state transitions | N/A — no roles; no state machine changed | N/A — nothing to cover |
| Claims | claims list cleared in the impl log | planned |

## Threat & Probe Matrix

| # | Probe | Expected | Row |
| --- | --- | --- | --- |
| P1 | log dir is a symlink to `/etc`-like dir | not followed, stderr fallback, target untouched | T23 |
| P2 | today's file name is a symlink / dir | not written, target untouched | T25 |
| P3 | planted files in the dir on prune | survive byte-identical | T5 |
| P4 | each §8b secret / personal shape at each level, capture and file | neither planted value | T15, T15b, T18 |
| P5 | user name via the log path in a warning or startup line | no path in any line | T23, T33, I1 |
| P6 | `RUST_LOG=trace` | no effect | I4, I5 |
| P7 | bad `--log-level` | exit 2, no dir, no socket | I3, I3b |
| P8 | init twice | `Err`, nothing created | T19 |
| P9 | stalled writer | caller returns | T28 |
| P10 | overlapping writers | whole lines | T27 |
| P11 | clock backwards onto a full day | no second marker, no writes | T8, T9 |
| P12 | leap day / invalid dates in names | parsed strictly | T9b, T5 |
| P13 | unknown `T` in `Redacted<T>` / `SecretBox<T>` | redacted | T17 |

## Siblings

| sibling | same effect | covered? | test row or known limit |
| --- | --- | --- | --- |
| `crates/agent/src/main.rs` stderr `fmt()` subscriber | sets the process subscriber | replaced by `logging::init` | I1, I4 |
| `crates/helper/src/main.rs` stderr `fmt()` subscriber | same | replaced | I2, I5 |
| `eprintln!` in both `main`s, `runtime::ping_cli` stderr writes | CLI output, not logs | unchanged (CLI output rule) | existing `ping_helper_cli.rs` |
| `tracing::` calls in `helper/src/server/*` (ids, kinds, codes) and `agent/src/ui/tray.rs` (`error = %e`, a tray-icon error) | write log lines | flow through the new sink unchanged; no personal data added | existing hostile test |
| `log`-crate records from `winit`/`tray-icon` | would be log lines | not forwarded (no `tracing-log` bridge) | Known limit 8 |
| default panic hook | prints panic text to stderr | not redirected to the file | Known limit 13 |
| test binaries spawning `agent` (`ping_helper_cli.rs`, `tray_quit.rs`, `helper/tests/agent_e2e.rs`) | would write into the real `~/Library/Logs` | set `HOME=<tempdir>` | §9b row |

## Outbound order

N/A — no outbound call or job.

## Known limits

1. Redaction is by type: a secret in a plain `String`, or one passed through `expose_secret()` at a log site, is not redacted (task §8 limit 1).
2. Lines queued when the process is killed with SIGKILL are lost (task §8 limit 2).
3. Helper logs are `0644` by design; they carry no secrets or personal data (task §8 limit 3).
4. The `<date>` in file names is the UTC date; files roll at 00:00 UTC, not local midnight.
5. The queue is lossy: with the worker stalled, lines past `LINE_BUFFER` (10 000) queued lines are dropped without a marker.
6. Only the last component of the log dir is checked for a symlink; parent components (`~/Library/Logs`) are followed. The dated file is checked with `lstat` then opened: a same-user swap between the two is not covered (the Agent dir is `0700`, the Helper dir root-owned `0755`).
7. The byte cap is counted by the writing process; two processes appending to the same day's file can together pass it.
8. `log`-crate records (from `winit`, `tray-icon`) are not forwarded to the file.
9. A failed open or write (disk full, permissions) drops that line silently, by design (§4c).
10. `ocui_core::logging` is `#[cfg(unix)]` (modes through `std::os::unix`).
11. The Agent's log dir comes from `$HOME`; unset or relative → stderr fallback with one warning.
12. The claim that `tracing-appender`'s own `max_log_files` prunes by prefix is from reading 0.2.x and is unverified; the custom writer is needed for the `0600` mode and the cap regardless.
13. Panic text goes to stderr through the default hook, not to the log file; only the types keep secrets out of it.

Items 4–13 go into the task doc's §8 Known limits through the Doc fixes rows below (the orchestrator edits the task doc).

## Doc fixes

| file:line | old | new |
| --- | --- | --- |
| `docs/03-backlog/tasks/p01-mvp/003-rolling-log-files-with-secrets-redacted-by-type.md` §2 last bullet | `` `ocui-core::logging::agent_log_dir()` — the path "View logs" opens `` | `` `ocui-core::logging::agent_log_dir(home)` — the path "View logs" opens (the Agent's `platform::home_dir()` supplies `home`) `` |
| same, §6 AC8 | `` `agent_log_dir()` returns the Agent's log directory (tested). `` | `` `agent_log_dir(home)` returns `<home>/Library/Logs/dev.ofsazib.openconnect-ui` (tested). `` |
| same, §2 Locations bullet and §6 AC1/AC2 | `agent.log.<date>` / `helper.log.<date>` | `agent.log.<YYYY-MM-DD, UTC>` / `helper.log.<YYYY-MM-DD, UTC>` |
| same, §8 cap bullet | `Exactly 10 MiB written → the next line is the \`log file full\` line, then nothing until the next day.` | `Lines are written while the file stays at or under 10 MiB minus the 14-byte \`log file full\` line; the first line that doesn't fit is replaced by that line (the file then ends at or under 10 MiB), then nothing until the next UTC day.` |
| same, §8b refused shapes | `` `Redacted(username)` with `?`, `%` and `{:#?}` `` | `` `Redacted::new(username)` with `?`, `%` and `{:#?}` `` |
| same, §13 last line | `test that a stalled writer doesn't block the logging call beyond the channel bound` | `test that a stalled writer doesn't block the logging call; past the 10 000-line bound, lines are dropped` |
| same, §8 Known limits | 1–3 | add Known limits 4–13 above |
| `docs/01-technical-specs/07-coding-standards/app.md` _Layout_ | (no test-support line) | add `crates/test-support/   dev-only: capture_logs() for log assertions (package ocui-test-support)` |
| same, _Security_ last bullet | `` Logs go to a rolling file in `~/Library/Logs/<bundle id>/` with secrets redacted by type `` | `` Logs go through `ocui_core::logging` to a daily file in `~/Library/Logs/<bundle id>/` (Agent, `0600`) or `/Library/Logs/<bundle id>/` (Helper as root, `0644`; stderr otherwise), 7 kept, 10 MiB cap, with secrets redacted by type `` |
| `docs/01-technical-specs/01-architecture/architecture.md` _Boundaries_ tree | `crates/core     ← no OS crates, #![forbid(unsafe_code)]` | same line, plus `  logging/      level, log paths, daily rolling file writer, subscriber setup` and `  redact        SecretString/SecretBox re-exports, Redacted<T>` |
| `crates/core/src/lib.rs:3-4` | `Holds what the Agent and the Helper share: the bundle id and the Agent ⇄ Helper IPC protocol ([`ipc`]). It depends on no OS crate and no async runtime` | `Holds what the Agent and the Helper share: the bundle id, the Agent ⇄ Helper IPC protocol ([`ipc`]), log setup ([`logging`]) and the redaction types ([`redact`]). It depends on no OS crate and no async runtime` |
| `crates/core/Cargo.toml` `description` | `IPC protocol types and session state machines` | `IPC protocol types, session state machines, log setup and redaction types` |
| `README.md` _Build and run_ | (no log text) | add: `--log-level <trace\|debug\|info\|warn\|error>` (default `info`, `RUST_LOG` ignored) on both binaries; Agent logs in `~/Library/Logs/dev.ofsazib.openconnect-ui/agent.log.<YYYY-MM-DD>`; Helper as root in `/Library/Logs/dev.ofsazib.openconnect-ui/`, otherwise stderr |

## Step-by-Step Instructions

1. Workspace `Cargo.toml`: member `crates/test-support`; `[workspace.dependencies]` `secrecy` (0.10.x), `tracing-appender` (0.2.x, `default-features = false`), `ocui-test-support = { path = "crates/test-support" }`. Agent and helper drop `tracing-subscriber` from `[dependencies]`; all three crates add `ocui-test-support` under `[dev-dependencies]`; core adds `secrecy`, `tracing`, `tracing-subscriber`, `tracing-appender` and dev-dep `tempfile`.
2. `crates/test-support/{Cargo.toml,src/lib.rs}`: `capture_logs`, `Captured`, T32.
3. `crates/core/tests/boundaries.rs`: new allow-list (T29), T30, T31 — red first.
4. `crates/core/src/logging/date.rs` + T9b (red → green).
5. `crates/core/src/logging/level.rs` + T11.
6. `crates/core/src/logging/spec.rs` + T2, T20.
7. `crates/core/src/logging/dir.rs` + T22, T24b-level unit cases.
8. `crates/core/src/logging/rolling.rs` + T4–T10, T25, T26.
9. `crates/core/src/logging/mod.rs` (`build`, `init`, `LogHandle`, `SinkOutcome`, `LogError`) + T1, T2b, T14, T18, T23, T24, T24b, T27, T28; `crates/core/tests/logging_init.rs` T19.
10. `crates/core/src/redact.rs` + T15, T15b, T16 (doctests), T17; `lib.rs` mods and docstring.
11. Agent: `cli.rs` `--log-level` + T12; `platform/{mod,macos}.rs` `home_dir`; `lib.rs` `log_sink`, `log_startup` + T33; `main.rs` new order; tests `ping_helper_cli.rs`, `tray_quit.rs` set `HOME`; new `tests/logging_cli.rs` I1, I3, I4, I6.
12. Helper: `cli.rs` + T13; `platform` `is_root`; `lib.rs` `log_sink`, `log_startup` + T3, T33; `main.rs`; `tests/agent_e2e.rs` sets `HOME`; new `tests/logging.rs` I2, I3b, I5.
13. Docs: the Doc fixes rows outside the task doc (README, app.md, architecture.md, core docstrings).
14. Runs (quick): `make x CMD="cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo nextest run -p ocui-core -p ocui-test-support -p agent -p helper -E '<changed tests>' && cargo test --doc -p ocui-core"` (exact filter in the impl log), the `cargo deny` probe, then `node scripts/claims-scan.mjs`.

## Self-review

| item | result | evidence |
| --- | --- | --- |
| 1 Guards and refusals | pass | G1–G6 each have threat line, allow-list, default branch and test (G1 T17, G2 T12/T13/I3, G3 T23/T24/T24b, G4 T5, G5 T25, G6 T19); refusals: exit 2 (G2), `Fallback(..)` + one warning (G3), dropped line (G5), `Err(AlreadyInitialised)` (G6) |
| 2 Kinds | pass | closed lists: levels (5, else exit 2); dir file types (`is_dir` passes; symlink → `Symlink`; every other type → `NotADirectory`); prune names (exact prefix + strict date + regular file, else kept); sinks (`File`, `Stderr`, fallback). Kinds named in the task doc — symlink, non-directory, `important.txt`, `agent.log.notadate` — are in T5/T23/T24 |
| 3 Locks | N/A | no lock beyond the `tracing-appender` channel; the rolling writer is owned by its one worker thread |
| 4 Tests | pass | every AC (8), §8 bullet (missing/wider/symlink/non-dir, 8 days, cap, clock back), §8b shape (7 + rotation + symlink), §9b line (4) and §13 line (11) has a row above; human-only line (Helper root path) marked N/A with reason |
| 5 Known limits | pass | 13 items; 4–13 carried to the task doc via Doc fixes |
| 6 Siblings | pass | `grep -rn 'tracing_subscriber\|tracing-subscriber' crates Cargo.toml` → the two `main.rs` + manifests; `grep -rn 'tracing::' crates/*/src` → helper server/connection/listener, agent tray; `grep -n 'Command::new' crates/*/tests` → agent spawns in `ping_helper_cli.rs`, `tray_quit.rs`, `agent_e2e.rs`; each is a Siblings row |
| 7 Doc fixes | pass | `grep -rn -i 'Library/Logs\|rolling\|RUST_LOG\|log-level' docs/01-technical-specs docs/00-requirements README.md crates` → app.md:139, architecture.md:5 and :42, tech spec:12, interface spec:68, requirements:141; app.md:139 gets a row; architecture.md:5/:42 and tech spec:12 stay true (rolling tracing file, root-owned Helper log, "a few days"); spec and register are not edited. `agent_log_dir()`, `Redacted(`, `Exactly 10 MiB` searched in the task doc → rows above |
| 8 Outbound order | N/A | no outbound calls |
| 9 Stale text | pass | no open decision; round 1; Rust idioms only |
