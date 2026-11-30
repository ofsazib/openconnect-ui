//! The Agent's log file end to end: `agent --ping-helper` against a Mach service nobody serves (exit 1,
//! no GUI needed), with `HOME` set to a temp dir.

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use ocui_core::logging::{Date, agent_log_dir};
use tempfile::TempDir;

/// `agent --ping-helper --test-mach-service <absent> <extra>` with `HOME`, `RUST_LOG` and cwd as
/// given.
fn run(
    home: Option<&std::ffi::OsStr>,
    cwd: &Path,
    rust_log: Option<&str>,
    extra: &[&str],
) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_agent"));
    cmd.current_dir(cwd)
        .arg("--ping-helper")
        .arg("--test-mach-service")
        .arg(format!(
            "{}.test.absent.{}",
            ocui_core::BUNDLE_ID,
            std::process::id()
        ))
        .args(extra)
        .env_remove("RUST_LOG");
    match home {
        Some(h) => cmd.env("HOME", h),
        None => cmd.env_remove("HOME"),
    };
    if let Some(v) = rust_log {
        cmd.env("RUST_LOG", v);
    }
    cmd.output().unwrap()
}

fn run_in(home: &TempDir, rust_log: Option<&str>, extra: &[&str]) -> Output {
    run(Some(home.path().as_os_str()), home.path(), rust_log, extra)
}

/// The one dated log file in the Agent's log dir under `home`, if any.
fn log_file(home: &Path) -> Option<PathBuf> {
    let dir = agent_log_dir(home);
    let entries: Vec<PathBuf> = fs::read_dir(&dir)
        .ok()?
        .map(|e| e.unwrap().path())
        .collect();
    assert!(entries.len() <= 1, "{entries:?}");
    entries.into_iter().next()
}

fn log_text(home: &Path) -> String {
    log_file(home).map_or_else(String::new, |p| fs::read_to_string(p).unwrap())
}

const UNREACHABLE: &str = "agent: cannot reach the Helper at ";

#[test]
fn agent_writes_info_lines_to_its_dated_file() {
    let home = tempfile::tempdir().unwrap();
    let out = run_in(&home, None, &[]);
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(err.starts_with(UNREACHABLE), "{err}");
    assert!(!err.contains("log_dir_unusable"), "{err}");

    let dir = agent_log_dir(home.path());
    assert_eq!(fs::metadata(&dir).unwrap().mode() & 0o7777, 0o700);
    let file = log_file(home.path()).expect("a log file");
    let name = file.file_name().unwrap().to_str().unwrap();
    let date = name.strip_prefix("agent.log.").expect(name);
    assert!(Date::parse_strict(date).is_some(), "{name}");
    assert_eq!(fs::metadata(&file).unwrap().mode() & 0o7777, 0o600);
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("event=\"started\""), "{text}");
    let home_name = home.path().file_name().unwrap().to_str().unwrap();
    assert!(!text.contains(home_name), "{text}");
    assert!(!text.contains(home.path().to_str().unwrap()), "{text}");
}

#[test]
fn bad_log_level_exits_2_and_creates_nothing() {
    for bad in ["INFO", "verbose", ""] {
        let home = tempfile::tempdir().unwrap();
        let out = run_in(&home, None, &["--log-level", bad]);
        assert_eq!(out.status.code(), Some(2), "{bad:?}");
        assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0, "{bad:?}");
    }
}

#[test]
fn rust_log_has_no_effect() {
    let home = tempfile::tempdir().unwrap();
    run_in(&home, Some("trace"), &[]);
    let text = log_text(home.path());
    assert!(text.contains("event=\"started\""), "{text}");
    assert!(!text.contains("event=\"log_level\""), "{text}");

    let home = tempfile::tempdir().unwrap();
    run_in(&home, Some("trace"), &["--log-level", "warn"]);
    let text = log_text(home.path());
    assert!(!text.contains("event=\"started\""), "{text}");

    let home = tempfile::tempdir().unwrap();
    run_in(&home, None, &["--log-level", "debug"]);
    let text = log_text(home.path());
    assert!(text.contains("event=\"log_level\" level=debug"), "{text}");
}

#[test]
fn file_in_place_of_log_dir_falls_back_and_runs() {
    let home = tempfile::tempdir().unwrap();
    let dir = agent_log_dir(home.path());
    fs::create_dir_all(dir.parent().unwrap()).unwrap();
    fs::write(&dir, b"planted").unwrap();
    let out = run_in(&home, None, &[]);
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8(out.stderr).unwrap();
    assert_eq!(err.matches("log_dir_unusable").count(), 1, "{err}");
    assert!(err.contains("reason=NotADirectory"), "{err}");
    assert!(err.contains(UNREACHABLE), "{err}");
    assert!(err.contains("event=\"started\""), "{err}");
    assert_eq!(fs::read(&dir).unwrap(), b"planted");
}

#[test]
fn unusable_home_logs_to_stderr_with_one_warning() {
    let cases: [Option<&str>; 3] = [None, Some(""), Some("rel/dir")];
    for home in cases {
        let cwd = tempfile::tempdir().unwrap();
        let out = run(home.map(std::ffi::OsStr::new), cwd.path(), None, &[]);
        assert_eq!(out.status.code(), Some(1), "{home:?}");
        let err = String::from_utf8(out.stderr).unwrap();
        assert_eq!(
            err.matches("log_dir_unusable").count(),
            1,
            "{home:?}: {err}"
        );
        assert!(err.contains("reason=NoHome"), "{home:?}: {err}");
        assert!(err.contains(UNREACHABLE), "{home:?}: {err}");
        assert_eq!(fs::read_dir(cwd.path()).unwrap().count(), 0, "{home:?}");
    }
}
