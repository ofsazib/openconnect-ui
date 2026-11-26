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

fn temp_file(name: &str, content: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ocui-it-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, content).unwrap();
    path
}

#[test]
fn disconnect_own_with_a_missing_file_sends_nothing_and_exits_0() {
    assert_eq!(
        run(&["--disconnect-own", "/nonexistent/ocui-it/run-profiles"]),
        0
    );
}

#[test]
fn disconnect_own_with_an_empty_file_exits_0() {
    let f = temp_file("empty", "");
    assert_eq!(run(&["--disconnect-own", f.to_str().unwrap()]), 0);
}

#[test]
fn disconnect_own_with_a_line_that_is_not_a_profile_id_exits_2() {
    for (name, content) in [
        ("x", "x\n"),
        ("mixed", "11111111-1111-4111-8111-111111111111\nnope\n"),
    ] {
        let f = temp_file(name, content);
        assert_eq!(run(&["--disconnect-own", f.to_str().unwrap()]), 2, "{name}");
    }
}

#[test]
fn disconnect_own_with_an_unreadable_path_exits_2() {
    let dir = std::env::temp_dir();
    assert_eq!(run(&["--disconnect-own", dir.to_str().unwrap()]), 2);
}

#[test]
fn any_other_argv_exits_2() {
    for args in [
        &["--foo"][..],
        &["--disconnect-own"],
        &["--disconnect-own", "a", "b"],
        &["x"],
        &["--disconnect-own=a"],
    ] {
        assert_eq!(run(args), 2, "{args:?}");
    }
}
