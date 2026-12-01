//! `logging::init` sets up logging once per process: the second call is refused with an error,
//! not a panic, and creates nothing. Alone in its file so no other test shares the process.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use ocui_core::logging::{self, FileSpec, LogConfig, LogError, LogLevel, Sink, SinkOutcome};

#[test]
fn second_init_returns_already_initialised() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let handle = logging::init(LogConfig {
        level: LogLevel::Info,
        sink: Sink::File(FileSpec::agent(first.path())),
    })
    .unwrap();
    assert_eq!(handle.outcome(), SinkOutcome::File);
    tracing::info!(event = "first-init");

    let again = logging::init(LogConfig {
        level: LogLevel::Trace,
        sink: Sink::File(FileSpec::agent(second.path())),
    });
    assert_eq!(again.err(), Some(LogError::AlreadyInitialised));
    assert!(!second.path().join("Library").exists(), "nothing created");
    assert_eq!(
        logging::init(LogConfig {
            level: LogLevel::Info,
            sink: Sink::Stderr,
        })
        .err(),
        Some(LogError::AlreadyInitialised)
    );

    tracing::info!(event = "still-first");
    drop(handle);
    let dir = logging::agent_log_dir(first.path());
    let files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1);
    let text = std::fs::read_to_string(&files[0]).unwrap();
    assert!(
        text.contains("first-init") && text.contains("still-first"),
        "{text}"
    );
}
