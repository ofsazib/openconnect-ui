//! `it-preflight`'s argv and run-profiles refusals (plan fix F2), none of which reach the Helper.

use std::path::PathBuf;
use std::process::Command;

fn run(args: &[&str]) -> i32 {
    Command::new(env!("CARGO_BIN_EXE_it-preflight"))
        .args(args)
        .output()
        .unwrap()
        .status
        .code()
        .unwrap()
}

/// `content` in a file inside a private temp directory (kept alive by the returned guard).
fn temp_file(name: &str, content: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(name);
    std::fs::write(&path, content).unwrap();
    (dir, path)
}

#[test]
fn disconnect_own_with_a_missing_file_sends_nothing_and_exits_0() {
    assert_eq!(
        run(&["--disconnect-own", "/nonexistent/ocui-it/run-profiles"]),
        0
    );
}

#[test]
fn the_equals_form_reads_the_same_file() {
    assert_eq!(
        run(&["--disconnect-own=/nonexistent/ocui-it/run-profiles"]),
        0
    );
}

#[test]
fn disconnect_own_with_an_empty_file_exits_0() {
    let (_dir, f) = temp_file("empty", "");
    assert_eq!(run(&["--disconnect-own", f.to_str().unwrap()]), 0);
}

#[test]
fn disconnect_own_with_a_line_that_is_not_a_profile_id_exits_2() {
    for (name, content) in [
        ("x", "x\n"),
        ("mixed", "11111111-1111-4111-8111-111111111111\nnope\n"),
    ] {
        let (_dir, f) = temp_file(name, content);
        assert_eq!(run(&["--disconnect-own", f.to_str().unwrap()]), 2, "{name}");
    }
}

#[test]
fn disconnect_own_with_an_unreadable_path_exits_2() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(run(&["--disconnect-own", dir.path().to_str().unwrap()]), 2);
}

#[test]
fn any_other_argv_exits_2() {
    for args in [
        &["--foo"][..],
        &["--disconnect-own"],
        &["--disconnect-own", "a", "b"],
        &["x"],
        &["--help"],
        &["--version"],
        &["--disconnect-own", "a", "--disconnect-own", "b"],
    ] {
        assert_eq!(run(args), 2, "{args:?}");
    }
}
