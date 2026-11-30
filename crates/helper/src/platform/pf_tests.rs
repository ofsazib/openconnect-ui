//! T17, T17b (task 032): the fixed-argv runners against fake programs.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ocui_core::killswitch::{PfCommand, PfError, RuleInput, rules};

use super::{run_boot_id, run_pfctl};

/// Writes an executable `/bin/sh` script `name` in `dir` with `body`.
fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let p = dir.join(name);
    fs::write(&p, format!("#!/bin/sh\n{body}")).unwrap();
    fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    p
}

/// A recorder: argv, the environment the shell got, and stdin, each to its own file.
fn recorder(dir: &Path, name: &str, tail: &str) -> PathBuf {
    let d = dir.display();
    script(
        dir,
        name,
        &format!(
            "printf '%s\\n' \"$@\" > '{d}/argv'\n/usr/bin/env > '{d}/env'\n/bin/cat > '{d}/stdin'\n{tail}"
        ),
    )
}

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(5)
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
    let pfctl = recorder(dir, "pfctl", "exit 0\n");
    let rules = rules::build(&RuleInput::Safe);
    for cmd in [
        PfCommand::Enable,
        PfCommand::Load,
        PfCommand::Flush,
        PfCommand::Release(ocui_core::killswitch::Token::parse_decimal("42").unwrap()),
    ] {
        let stdin = cmd.stdin().then_some(&rules);
        run_pfctl(&pfctl, cmd, stdin, soon()).unwrap();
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
    let failing = script(dir, "fail", "exit 3\n");
    assert_eq!(
        run_pfctl(&failing, PfCommand::Flush, None, soon()),
        Err(PfError::Exit(Some(3)))
    );
    assert!(matches!(
        run_pfctl(&dir.join("absent"), PfCommand::Flush, None, soon()),
        Err(PfError::Spawn(_))
    ));
}

/// The deadline of a stalled run (after the script's first exec, see [`staller`]).
const STALL_DEADLINE: Duration = Duration::from_secs(8);

/// Blocks on a FIFO nobody writes after recording its pid; it is run once with `warm` first (it
/// exits at once), so the stalled run is not the script's first exec (macOS checks a new
/// executable on its first run, which can take seconds on a loaded host).
fn staller(dir: &Path, name: &str) -> PathBuf {
    let fifo = dir.join(format!("{name}.fifo"));
    nix::unistd::mkfifo(&fifo, nix::sys::stat::Mode::from_bits_truncate(0o600)).unwrap();
    let d = dir.display();
    let p = script(
        dir,
        name,
        &format!(
            "[ \"$1\" = warm ] && exit 0\necho $$ > '{d}/{name}.pid'\nread x < '{}'\n",
            fifo.display()
        ),
    );
    let warm = super::run_fixed(
        &p,
        &["warm".to_owned()],
        None,
        Instant::now() + Duration::from_secs(60),
    );
    assert!(warm.is_ok_and(|f| f.status.success()));
    p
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
    let ok = recorder(dir, "sysctl", &format!("printf '{UUID}\\n'\n"));
    assert_eq!(run_boot_id(&ok, soon()).unwrap().as_str(), UUID);
    let argv = fs::read_to_string(dir.join("argv")).unwrap();
    assert_eq!(argv, "-n\nkern.bootsessionuuid\n");
    for k in env_keys(dir) {
        assert!(SHELL_OWN.contains(&k.as_str()), "{k}");
    }
    let no_newline = script(dir, "s0", &format!("printf '{UUID}'\n"));
    assert!(run_boot_id(&no_newline, soon()).is_some());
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
    for (i, (name, body)) in rows.iter().enumerate() {
        let p = script(dir, &format!("s{}", i + 1), body);
        assert!(run_boot_id(&p, soon()).is_none(), "{name}");
    }
    let stall = staller(dir, "sysctl-stall");
    assert!(run_boot_id(&stall, Instant::now() + STALL_DEADLINE).is_none());
    assert_reaped(dir, "sysctl-stall");
    assert!(run_boot_id(&dir.join("absent"), soon()).is_none());
}
