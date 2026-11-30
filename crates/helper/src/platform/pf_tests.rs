//! T17, T17b (task 032): the fixed-argv runners against fake programs.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ocui_core::killswitch::{PfCommand, PfError, RuleInput, rules};
use ocui_test_support::budget::{self, deadline};

use super::{run_boot_id, run_pfctl};

/// Writes and warms the `/bin/sh` script `name` in `dir` ([`budget::write_script`]): no timed
/// run below is a script's first run.
fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let p = dir.join(name);
    budget::write_script(&p, body);
    p
}

/// A recorder: argv, the environment the shell got, and stdin, each to its own file, then the
/// shell text in `<dir>/tail` ([`set_tail`]; read by the shell, not run as a new program, so one
/// warmed script serves every row of a test).
fn recorder(dir: &Path, name: &str) -> PathBuf {
    let d = dir.display();
    set_tail(dir, "");
    script(
        dir,
        name,
        &format!(
            "printf '%s\\n' \"$@\" > '{d}/argv'\n/usr/bin/env > '{d}/env'\n/bin/cat > '{d}/stdin'\n. '{d}/tail'\n"
        ),
    )
}

/// Sets what the recorder runs after recording.
fn set_tail(dir: &Path, tail: &str) {
    fs::write(dir.join("tail"), tail).unwrap();
}

/// The variables a `/bin/sh` started with an empty environment sets itself.
const SHELL_OWN: [&str; 3] = ["PWD", "SHLVL", "_"];

fn env_keys(dir: &Path) -> Vec<String> {
    fs::read_to_string(dir.join("env"))
        .unwrap()
        .lines()
        .map(|l| l.split('=').next().unwrap().to_owned())
        .collect()
}

/// T17: pfctl gets exactly `cmd.argv()`, the rules on stdin only for `Load`, an empty
/// environment; a non-zero exit is `Exit`, a missing program `Spawn`.
#[test]
fn runner_fixed_argv_stdin_env() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let pfctl = recorder(dir, "pfctl");
    set_tail(dir, "exit 0\n");
    let rules = rules::build(&RuleInput::Safe);
    for cmd in [
        PfCommand::Enable,
        PfCommand::Load,
        PfCommand::Flush,
        PfCommand::Release(ocui_core::killswitch::Token::parse_decimal("42").unwrap()),
    ] {
        let stdin = cmd.stdin().then_some(&rules);
        run_pfctl(&pfctl, cmd, stdin, deadline()).unwrap();
        let argv: Vec<String> = fs::read_to_string(dir.join("argv"))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
        assert_eq!(argv, cmd.argv(), "{cmd:?}");
        let got = fs::read_to_string(dir.join("stdin")).unwrap();
        if cmd == PfCommand::Load {
            assert_eq!(got, rules.as_str());
        } else {
            assert_eq!(got, "", "{cmd:?}");
        }
        for k in env_keys(dir) {
            assert!(SHELL_OWN.contains(&k.as_str()), "{cmd:?}: {k}");
        }
    }
    set_tail(dir, "exit 3\n");
    assert_eq!(
        run_pfctl(&pfctl, PfCommand::Flush, None, deadline()),
        Err(PfError::Exit(Some(3)))
    );
    assert!(matches!(
        run_pfctl(&dir.join("absent"), PfCommand::Flush, None, deadline()),
        Err(PfError::Spawn(_))
    ));
}

/// The deadline of a stalled run (the script is warmed, so the stalled run is not its first).
const STALL_DEADLINE: Duration = Duration::from_secs(8);

/// Blocks on a FIFO nobody writes after recording its pid.
fn staller(dir: &Path, name: &str) -> PathBuf {
    let fifo = dir.join(format!("{name}.fifo"));
    nix::unistd::mkfifo(&fifo, nix::sys::stat::Mode::from_bits_truncate(0o600)).unwrap();
    let d = dir.display();
    script(
        dir,
        name,
        &format!(
            "echo $$ > '{d}/{name}.pid'\nread x < '{}'\n",
            fifo.display()
        ),
    )
}

fn assert_reaped(dir: &Path, name: &str) {
    let pid: i32 = fs::read_to_string(dir.join(format!("{name}.pid")))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert_eq!(
        nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None),
        Err(nix::errno::Errno::ESRCH)
    );
}

/// T17 / P7: a stalled pfctl is killed and reaped at the deadline.
#[test]
fn stalled_pfctl_times_out_and_is_reaped() {
    let tmp = tempfile::tempdir().unwrap();
    let p = staller(tmp.path(), "pfctl");
    let started = Instant::now();
    let r = run_pfctl(&p, PfCommand::Flush, None, Instant::now() + STALL_DEADLINE);
    assert_eq!(r, Err(PfError::TimedOut));
    assert!(started.elapsed() < STALL_DEADLINE + Duration::from_secs(2));
    assert_reaped(tmp.path(), "pfctl");
}

const UUID: &str = "0d4a3c4e-8b1f-4c2a-9e3d-5f6a7b8c9d0e";

/// T17b (R2): sysctl gets exactly `-n kern.bootsessionuuid` and an empty environment; only exit
/// 0 with one UUID line is a boot id.
#[test]
fn boot_id_runner() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let sysctl = recorder(dir, "sysctl");
    set_tail(dir, &format!("printf '{UUID}\\n'\n"));
    assert_eq!(run_boot_id(&sysctl, deadline()).unwrap().as_str(), UUID);
    let argv = fs::read_to_string(dir.join("argv")).unwrap();
    assert_eq!(argv, "-n\nkern.bootsessionuuid\n");
    for k in env_keys(dir) {
        assert!(SHELL_OWN.contains(&k.as_str()), "{k}");
    }
    set_tail(dir, &format!("printf '{UUID}'\n"));
    assert!(run_boot_id(&sysctl, deadline()).is_some());
    let rows = [
        ("empty", String::new()),
        ("abc", "printf 'abc\\n'\n".to_owned()),
        ("two lines", format!("printf '{UUID}\\n{UUID}\\n'\n")),
        ("trailing text", format!("printf '{UUID} x\\n'\n")),
        ("two newlines", format!("printf '{UUID}\\n\\n'\n")),
        (
            "4097 bytes",
            "i=0; while [ $i -lt 4097 ]; do printf a; i=$((i+1)); done\n".to_owned(),
        ),
        ("exit 1", format!("printf '{UUID}\\n'\nexit 1\n")),
    ];
    for (name, tail) in &rows {
        set_tail(dir, tail);
        assert!(run_boot_id(&sysctl, deadline()).is_none(), "{name}");
    }
    let stall = staller(dir, "sysctl-stall");
    assert!(run_boot_id(&stall, Instant::now() + STALL_DEADLINE).is_none());
    assert_reaped(dir, "sysctl-stall");
    assert!(run_boot_id(&dir.join("absent"), deadline()).is_none());
}
