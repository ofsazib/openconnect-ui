//! Log setup shared by the Agent and the Helper: one `tracing` subscriber, plain text, a level
//! from `--log-level` (the `RUST_LOG` environment variable is never read), writing through
//! `tracing-appender`'s non-blocking worker thread to either a daily rolling file or stderr.
//!
//! - The file sink ([`Sink::File`]) writes `<dir>/<binary>.log.<YYYY-MM-DD, UTC>`, keeps
//!   [`KEEP_FILES`] dated files per binary and caps each at [`MAX_FILE_BYTES`] (the last line
//!   written in a full day is [`FULL_LINE`]).
//! - A log directory that is a symlink or not a directory, or can't be created, and a missing
//!   home directory ([`Sink::Unusable`]) switch the sink to stderr with one
//!   `log_dir_unusable` warning that names the reason, not the path.
//! - Lines are queued for the worker (at most [`LINE_BUFFER`]; past it, new lines are dropped),
//!   so the thread that logs never waits for a write.

mod date;
mod dir;
mod level;
mod rolling;
mod spec;

use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};

use tracing::Dispatch;
use tracing_appender::non_blocking::{NonBlocking, NonBlockingBuilder, WorkerGuard};

pub use date::Date;
pub use dir::DirProblem;
pub use level::{LOG_LEVEL_NAMES, LogLevel, UnknownLogLevel};
pub use rolling::{Clock, RollingFile, SystemClock, file_name};
pub use spec::{
    Binary, FULL_LINE, FileSpec, KEEP_FILES, LINE_BUFFER, MAX_FILE_BYTES, agent_log_dir,
    helper_log_dir,
};

/// Where the lines go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sink {
    /// The daily rolling files of this spec (stderr when its directory is unusable).
    File(FileSpec),
    /// Stderr (the Helper when not root).
    Stderr,
    /// Stderr, because the caller found no usable log directory (the Agent without a home).
    Unusable(DirProblem),
}

/// What [`init`] set up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SinkOutcome {
    /// The rolling files.
    File,
    /// Stderr, as asked.
    Stderr,
    /// Stderr in place of the files, for this reason (one warning was logged).
    Fallback(DirProblem),
}

/// The log level and sink.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogConfig {
    /// The lowest level written.
    pub level: LogLevel,
    /// Where lines go.
    pub sink: Sink,
}

/// Keeps the writer thread running; dropping it flushes the queued lines (waiting at most about
/// a second). Hold it in `main` until the process exits.
#[must_use = "dropping the handle stops the log writer"]
pub struct LogHandle {
    _guard: WorkerGuard,
    outcome: SinkOutcome,
}

impl LogHandle {
    /// What was set up.
    #[must_use]
    pub fn outcome(&self) -> SinkOutcome {
        self.outcome
    }
}

/// Why [`init`] refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum LogError {
    /// Logging was already set up in this process.
    #[error("logging is already set up")]
    AlreadyInitialised,
}

static INITIALISED: AtomicBool = AtomicBool::new(false);

/// Sets up the process's logging, once. Call it in `main` after the flags are parsed and keep
/// the returned handle until `main` returns.
///
/// # Errors
/// [`LogError::AlreadyInitialised`] on every call after the first (nothing is created then).
pub fn init(config: LogConfig) -> Result<LogHandle, LogError> {
    if INITIALISED
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err(LogError::AlreadyInitialised);
    }
    let (dispatch, guard, outcome) = build(config, SystemClock, io::stderr());
    tracing::dispatcher::set_global_default(dispatch).map_err(|_| LogError::AlreadyInitialised)?;
    Ok(LogHandle {
        _guard: guard,
        outcome,
    })
}

/// Builds the subscriber for `config` without installing it: the directory is checked (and
/// created) here, on the calling thread; every file open and write runs on the worker thread.
pub(crate) fn build<C: Clock, W: Write + Send + 'static>(
    config: LogConfig,
    clock: C,
    stderr: W,
) -> (Dispatch, WorkerGuard, SinkOutcome) {
    let (writer, outcome): (Box<dyn Write + Send>, SinkOutcome) = match config.sink {
        Sink::File(spec) => match dir::prepare_dir(&spec) {
            Ok(()) => (Box::new(RollingFile::new(&spec, clock)), SinkOutcome::File),
            Err(problem) => (Box::new(stderr), SinkOutcome::Fallback(problem)),
        },
        Sink::Stderr => (Box::new(stderr), SinkOutcome::Stderr),
        Sink::Unusable(problem) => (Box::new(stderr), SinkOutcome::Fallback(problem)),
    };
    let (writer, guard) = NonBlockingBuilder::default()
        .buffered_lines_limit(LINE_BUFFER)
        .lossy(true)
        .thread_name("ocui-log-writer")
        .finish(writer);
    let dispatch = Dispatch::new(subscriber(writer.clone(), config.level));
    if let SinkOutcome::Fallback(problem) = outcome {
        // Logged at warn whatever the level, so the fallback is always visible once.
        let warn = Dispatch::new(subscriber(writer, LogLevel::Warn));
        tracing::dispatcher::with_default(&warn, || {
            tracing::warn!(event = "log_dir_unusable", reason = ?problem);
        });
    }
    (dispatch, guard, outcome)
}

fn subscriber(writer: NonBlocking, level: LogLevel) -> impl tracing::Subscriber + Send + Sync {
    tracing_subscriber::fmt()
        .with_writer(writer)
        .with_ansi(false)
        .with_max_level(level.filter())
        .finish()
}

#[cfg(test)]
mod tests {
    use super::rolling::tests::FakeClock;
    use super::*;
    use crate::redact::tests::{SECRET, USER, shapes};
    use ocui_test_support::SharedBuf;
    use std::fs;
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;
    use std::sync::{Arc, Barrier, mpsc};
    use std::time::Duration;

    fn file_config(spec: FileSpec, level: LogLevel) -> LogConfig {
        LogConfig {
            level,
            sink: Sink::File(spec),
        }
    }

    fn mode(p: &Path) -> u32 {
        fs::symlink_metadata(p).unwrap().mode() & 0o7777
    }

    fn temp_spec(dir: &Path, binary: Binary) -> FileSpec {
        FileSpec {
            dir: dir.to_path_buf(),
            dir_owner: None,
            ..match binary {
                Binary::Agent => FileSpec::agent(Path::new("/")),
                Binary::Helper => FileSpec::helper_root(),
            }
        }
    }

    #[test]
    fn agent_file_sink_creates_0700_dir_and_0600_dated_file() {
        let home = tempfile::tempdir().unwrap();
        let spec = FileSpec::agent(home.path());
        let dir = spec.dir.clone();
        let (dispatch, guard, outcome) = build(
            file_config(spec, LogLevel::Info),
            FakeClock::at("2026-11-25"),
            SharedBuf::default(),
        );
        assert_eq!(outcome, SinkOutcome::File);
        tracing::dispatcher::with_default(&dispatch, || tracing::info!(event = "hello-file"));
        drop(guard);
        assert_eq!(
            dir,
            home.path().join("Library/Logs/dev.ofsazib.openconnect-ui")
        );
        assert_eq!(mode(&dir), 0o700);
        let file = dir.join("agent.log.2026-11-25");
        assert_eq!(mode(&file), 0o600);
        let text = fs::read_to_string(&file).unwrap();
        assert!(
            text.contains("INFO") && text.contains("hello-file"),
            "{text}"
        );
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    }

    #[test]
    fn helper_spec_in_tempdir_creates_0755_dir_and_0644_file() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("helper-logs");
        let (dispatch, guard, outcome) = build(
            file_config(temp_spec(&dir, Binary::Helper), LogLevel::Info),
            FakeClock::at("2026-11-25"),
            SharedBuf::default(),
        );
        assert_eq!(outcome, SinkOutcome::File);
        tracing::dispatcher::with_default(&dispatch, || tracing::info!(event = "hello-helper"));
        drop(guard);
        assert_eq!(mode(&dir), 0o755);
        let file = dir.join("helper.log.2026-11-25");
        assert_eq!(mode(&file), 0o644);
        assert!(fs::read_to_string(file).unwrap().contains("hello-helper"));
    }

    #[test]
    fn level_filter_table() {
        let levels = [
            LogLevel::Trace,
            LogLevel::Debug,
            LogLevel::Info,
            LogLevel::Warn,
            LogLevel::Error,
        ];
        for (rank, level) in levels.iter().enumerate() {
            let tmp = tempfile::tempdir().unwrap();
            let (dispatch, guard, _) = build(
                file_config(temp_spec(tmp.path(), Binary::Agent), *level),
                FakeClock::at("2026-11-25"),
                SharedBuf::default(),
            );
            tracing::dispatcher::with_default(&dispatch, || {
                tracing::trace!("ev-0");
                tracing::debug!("ev-1");
                tracing::info!("ev-2");
                tracing::warn!("ev-3");
                tracing::error!("ev-4");
            });
            drop(guard);
            let text =
                fs::read_to_string(tmp.path().join("agent.log.2026-11-25")).unwrap_or_default();
            for ev in 0..5 {
                assert_eq!(
                    text.contains(&format!("ev-{ev}")),
                    ev >= rank,
                    "level {level}, event {ev}: {text}"
                );
            }
        }
    }

    #[test]
    fn refused_shapes_never_reach_the_file() {
        let tmp = tempfile::tempdir().unwrap();
        let (dispatch, guard, _) = build(
            file_config(temp_spec(tmp.path(), Binary::Agent), LogLevel::Trace),
            FakeClock::at("2026-11-25"),
            SharedBuf::default(),
        );
        let all = shapes();
        tracing::dispatcher::with_default(&dispatch, || {
            for shape in &all {
                (shape.emit)();
            }
        });
        drop(guard);
        let text = fs::read_to_string(tmp.path().join("agent.log.2026-11-25")).unwrap();
        for shape in &all {
            let tag = format!("shape=\"{}\"", shape.name);
            assert_eq!(text.matches(&tag).count(), shape.events, "{}", shape.name);
        }
        assert!(text.contains("[REDACTED]") && text.contains("[redacted]"));
        assert!(!text.contains(SECRET), "{text}");
        assert!(!text.contains(USER), "{text}");
    }

    fn assert_falls_back(sink: Sink, want: DirProblem, untouched: &Path) {
        let stderr = SharedBuf::default();
        let before: Vec<_> = fs::read_dir(untouched)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        let (dispatch, guard, outcome) = build(
            LogConfig {
                level: LogLevel::Error,
                sink,
            },
            FakeClock::at("2026-11-25"),
            stderr.clone(),
        );
        assert_eq!(outcome, SinkOutcome::Fallback(want));
        tracing::dispatcher::with_default(&dispatch, || tracing::error!(event = "after-fallback"));
        drop(guard);
        let text = stderr.text();
        assert_eq!(text.matches("log_dir_unusable").count(), 1, "{text}");
        assert!(text.contains(&format!("reason={want:?}")), "{text}");
        assert!(text.contains("WARN"), "{text}");
        assert!(text.contains("after-fallback"), "{text}");
        assert!(!text.contains('/'), "no path in the lines: {text}");
        let after: Vec<_> = fs::read_dir(untouched)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert_eq!(before, after);
    }

    #[test]
    fn symlinked_dir_falls_back_to_stderr_once() {
        let tmp = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let link = tmp.path().join("logs");
        std::os::unix::fs::symlink(target.path(), &link).unwrap();
        assert_falls_back(
            Sink::File(temp_spec(&link, Binary::Agent)),
            DirProblem::Symlink,
            target.path(),
        );
        assert_eq!(fs::read_dir(target.path()).unwrap().count(), 0);
    }

    #[test]
    fn non_directory_log_dir_falls_back_to_stderr_once() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("logs");
        fs::write(&file, b"x").unwrap();
        assert_falls_back(
            Sink::File(temp_spec(&file, Binary::Agent)),
            DirProblem::NotADirectory,
            tmp.path(),
        );
        assert_eq!(fs::read(&file).unwrap(), b"x");

        let sock = tmp.path().join("s.sock");
        let _l = std::os::unix::net::UnixListener::bind(&sock).unwrap();
        assert_falls_back(
            Sink::File(temp_spec(&sock, Binary::Agent)),
            DirProblem::NotADirectory,
            tmp.path(),
        );
    }

    #[test]
    fn unusable_sink_warns_once_with_reason() {
        let tmp = tempfile::tempdir().unwrap();
        assert_falls_back(
            Sink::Unusable(DirProblem::NoHome),
            DirProblem::NoHome,
            tmp.path(),
        );
    }

    #[test]
    fn stderr_sink_writes_to_stderr_without_warning() {
        let stderr = SharedBuf::default();
        let (dispatch, guard, outcome) = build(
            LogConfig {
                level: LogLevel::Info,
                sink: Sink::Stderr,
            },
            FakeClock::at("2026-11-25"),
            stderr.clone(),
        );
        assert_eq!(outcome, SinkOutcome::Stderr);
        tracing::dispatcher::with_default(&dispatch, || tracing::info!(event = "to-stderr"));
        drop(guard);
        let text = stderr.text();
        assert!(text.contains("to-stderr"), "{text}");
        assert!(!text.contains("log_dir_unusable"), "{text}");
        assert!(!text.contains('\x1b'), "no ANSI: {text:?}");
    }

    #[test]
    fn two_threads_overlapping_write_whole_lines() {
        let tmp = tempfile::tempdir().unwrap();
        let (dispatch, guard, _) = build(
            file_config(temp_spec(tmp.path(), Binary::Agent), LogLevel::Info),
            FakeClock::at("2026-11-25"),
            SharedBuf::default(),
        );
        let barrier = Arc::new(Barrier::new(2));
        let threads: Vec<_> = ["A", "B"]
            .into_iter()
            .map(|name| {
                let d = dispatch.clone();
                let b = Arc::clone(&barrier);
                std::thread::spawn(move || {
                    tracing::dispatcher::with_default(&d, || {
                        b.wait();
                        for n in 0..200 {
                            tracing::info!(thread = name, n);
                        }
                    });
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        drop(guard);
        let text = fs::read_to_string(tmp.path().join("agent.log.2026-11-25")).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 400);
        for name in ["A", "B"] {
            for n in 0..200 {
                let want = format!("thread=\"{name}\" n={n}");
                assert_eq!(
                    lines.iter().filter(|l| l.ends_with(&want)).count(),
                    1,
                    "{want}"
                );
            }
        }
        for l in lines {
            assert_eq!(l.matches("thread=").count(), 1, "{l}");
        }
    }

    /// A writer that blocks its first write until the test releases it.
    struct Stalled {
        release: mpsc::Receiver<()>,
        stalled: bool,
    }

    impl Write for Stalled {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if !self.stalled {
                self.stalled = true;
                let _ = self.release.recv();
            }
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn stalled_writer_never_blocks_the_caller() {
        let (release_tx, release_rx) = mpsc::channel();
        let (dispatch, guard, _) = build(
            LogConfig {
                level: LogLevel::Info,
                sink: Sink::Stderr,
            },
            FakeClock::at("2026-11-25"),
            Stalled {
                release: release_rx,
                stalled: false,
            },
        );
        let (done_tx, done_rx) = mpsc::channel();
        let logger = std::thread::spawn(move || {
            tracing::dispatcher::with_default(&dispatch, || {
                for n in 0..(LINE_BUFFER + 100) {
                    tracing::info!(n);
                }
            });
            done_tx.send(()).unwrap();
        });
        let finished = done_rx.recv_timeout(Duration::from_secs(5));
        release_tx.send(()).unwrap();
        logger.join().unwrap();
        drop(guard);
        assert!(finished.is_ok(), "logging blocked on a stalled writer");
    }
}
