//! The Agent opens its Profile store at start-up (`HOME` points at a temp dir) and logs the
//! outcome (to its log file under `$HOME/Library/Logs/<bundle id>/`) with line and field only; a file that fails to load is left as it is. Runs the real
//! menu-bar loop with `--self-test-quit`, so it needs a logged-in GUI session (`WindowServer`).

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::fs;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use ocui_core::logging::agent_log_dir;
use ocui_core::profile::SCHEMA_VERSION;

// `SCHEMA_VERSION + 1` (the first unsupported version) cannot overflow.
const _: () = assert!(SCHEMA_VERSION < i64::MAX);

const ID: &str = "3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f";
const ID2: &str = "6a7b8c9d-0e1f-4a2b-9c3d-4e5f6a7b8c9d";
const MARKERS: [&str; 3] = ["markerhost", "markeruser", "markergroup"];

fn profile(id: &str, name: &str, extra: &str) -> String {
    format!(
        "[[profile]]\nid = \"{id}\"\nname = \"{name}\"\nserver_url = \"https://markerhost.example\"\nusername = \"markeruser\"\nauth_group = \"MarkerGroup\"\n{extra}"
    )
}

fn run_agent(home: &Path) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_agent"))
        .arg("--self-test-quit")
        .env("HOME", home)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(30);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > end {
            child.kill().unwrap();
            panic!("the agent did not quit within 30 s");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    child.wait_with_output().unwrap()
}

/// The Agent's stderr plus every file in its log dir under `home`.
fn logs(home: &Path, out: &Output) -> String {
    let mut text = String::from_utf8_lossy(&out.stderr).into_owned();
    if let Ok(entries) = fs::read_dir(agent_log_dir(home)) {
        for e in entries {
            text.push_str(&fs::read_to_string(e.unwrap().path()).unwrap());
        }
    }
    text
}

fn profile_file(home: &Path) -> std::path::PathBuf {
    home.join("Library/Application Support/dev.ofsazib.openconnect-ui/profiles.toml")
}

fn write_profiles(home: &Path, text: &str) {
    let path = profile_file(home);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn agent_start_logs_profile_load_failure_without_values() {
    let rows = [
        (
            format!(
                "schema_version = 1\n{}password = \"markeruser\"\n",
                profile(ID, "Work", "")
            ),
            "line 8: unknown key `password`",
        ),
        (
            format!(
                "schema_version = {}\n{}",
                SCHEMA_VERSION + 1,
                profile(ID, "Work", "")
            ),
            "line 1: field `schema_version`",
        ),
        (
            format!(
                "schema_version = 1\n{}",
                profile(ID, "Work", "").replace("https://markerhost", "http://markerhost")
            ),
            "line 5 (profile 3f2b8c1e-9a4d-4b6e-8f10-2a3b4c5d6e7f): field `server_url`",
        ),
    ];
    for (text, want) in rows {
        let home = tempfile::tempdir().unwrap();
        write_profiles(home.path(), &text);
        let out = run_agent(home.path());
        let log = logs(home.path(), &out);
        assert_eq!(out.status.code(), Some(0), "{log}");
        assert!(log.contains("profiles_load_failed"), "{log}");
        assert!(log.contains(want), "{want}: {log}");
        for m in MARKERS {
            assert!(!log.to_lowercase().contains(m), "{m}: {log}");
        }
        assert_eq!(fs::read_to_string(profile_file(home.path())).unwrap(), text);
    }
}

#[test]
fn agent_start_logs_profile_count() {
    let home = tempfile::tempdir().unwrap();
    let text = format!(
        "schema_version = 1\n{}\n{}",
        profile(ID, "Work", ""),
        profile(ID2, "Home", "")
    );
    write_profiles(home.path(), &text);
    let out = run_agent(home.path());
    let log = logs(home.path(), &out);
    assert_eq!(out.status.code(), Some(0), "{log}");
    assert!(log.contains("event=\"profiles_loaded\" count=2"), "{log}");
    assert_eq!(fs::read_to_string(profile_file(home.path())).unwrap(), text);
}
