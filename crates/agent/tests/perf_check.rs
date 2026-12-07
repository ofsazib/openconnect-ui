//! Task 017: `scripts/app-perf.sh` (the `make perf` measurement) against a stub Agent and fake
//! `ps` / `launchctl` on `PATH`, and against the real Agent with the `perf-selftest` busy loop;
//! the `--perf-quit-after-secs` Quit path; `make perf`'s session check and cleared test settings;
//! `make help` / `make check`'s target lists; and `scripts/check-x86.sh` (the Intel step of
//! `make typecheck`) on a planted arm64-only crate and with a fake `rustup`.
//! The real-Agent cases need a logged-in GUI session, like `tray_quit`.

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed unwrap is a failed test"
)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

/// make's own state variables: a child make started with them inherits the parent's flags
/// (task 000.01.01), so every `make` run here drops them.
const MAKE_ENV_VARS: [&str; 3] = ["MAKEFLAGS", "MFLAGS", "MAKELEVEL"];

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn script(name: &str) -> PathBuf {
    repo().join("scripts").join(name)
}

/// Writes an executable shell script `name` with `body` into `dir`.
fn fake(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/bash\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// A temp dir with fake `launchctl` (prints `session`) and `ps` (prints the lines of `ps-values`
/// in turn, repeating the last; appends its argv and `LC_ALL` to `ps-calls`), plus a stub Agent.
/// `awk` is a pass-through to `/usr/bin/awk`. If `term-on` holds `ps <n>`, the `n`-th `ps` call, or
/// if it holds `report`, the first `awk` call (the script's report, after the window), first sends
/// TERM to the measured pid and returns only once that pid is gone or a zombie (`term-agent`:
/// `/bin/ps -o stat=`, 30 s bound).
struct Fakes {
    dir: tempfile::TempDir,
}

/// What the stub Agent does (closed list).
#[derive(Clone, Copy)]
enum Stub {
    /// Sleeps the `--perf-quit-after-secs` value, then exits with this status.
    QuitAfter(u8),
    /// Exits 0 at once.
    ExitNow,
    /// Ignores the flag and sleeps an hour.
    Hang,
    /// Waits on a background `/bin/sleep 3600`; on TERM kills it and exits with this status.
    ExitOnTerm(u8),
}

/// When the fakes send TERM to the measured pid (see `Fakes`).
#[derive(Clone, Copy)]
enum Term {
    /// On this call of the fake `ps` (a sample of the window).
    OnPs(u32),
    /// On the script's first `awk` call: its report, after the window and before Quit is due.
    OnReport,
}

impl Fakes {
    fn new(session: &str, ps_values: &[&str]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        fake(d, "launchctl", &format!("printf '%s\\n' '{session}'"));
        fs::write(d.join("ps-values"), ps_values.join("\n") + "\n").unwrap();
        // Sends TERM to the pid in $1, then waits (`/bin/ps`, 30 s bound) until it is gone or a
        // zombie.
        fake(
            d,
            "term-agent",
            "kill -TERM \"$1\" 2>/dev/null\n\
             for ((i = 0; i < 600; i++)); do\n\
               st=$(/bin/ps -o stat= -p \"$1\" 2>/dev/null)\n\
               case $st in ''|Z*) exit 0 ;; esac\n\
               /bin/sleep 0.05\n\
             done",
        );
        fake(
            d,
            "ps",
            &format!(
                "d='{}'\necho \"LC_ALL=${{LC_ALL:-}} $*\" >> \"$d/ps-calls\"\n\
                 n=$(( $(wc -l < \"$d/ps-calls\") ))\n\
                 pid=; prev=\n\
                 for a in \"$@\"; do [ \"$prev\" = -p ] && pid=$a; prev=$a; done\n\
                 echo \"$pid\" > \"$d/agent-pid\"\n\
                 if [ -f \"$d/term-on\" ] && [ \"$(cat \"$d/term-on\")\" = \"ps $n\" ]; then\n\
                   \"$d/term-agent\" \"$pid\"\n\
                 fi\n\
                 total=$(( $(wc -l < \"$d/ps-values\") ))\n\
                 [ \"$n\" -le \"$total\" ] || n=$total\n\
                 sed -n \"${{n}}p\" \"$d/ps-values\"",
                d.display()
            ),
        );
        fake(
            d,
            "awk",
            &format!(
                "d='{}'\n\
                 if [ -f \"$d/term-on\" ] && [ \"$(cat \"$d/term-on\")\" = report ] && [ ! -f \"$d/termed\" ]; then\n\
                   : > \"$d/termed\"\n\
                   \"$d/term-agent\" \"$(cat \"$d/agent-pid\")\"\n\
                 fi\n\
                 exec /usr/bin/awk \"$@\"",
                d.display()
            ),
        );
        // macOS checks a new executable on its first run, which can take seconds under load: run
        // each fake once now, so that cost doesn't land inside a measurement.
        for (name, args) in [
            ("launchctl", &[][..]),
            ("ps", &[][..]),
            ("awk", &["BEGIN {}"][..]),
            ("term-agent", &[][..]),
        ] {
            Command::new(d.join(name)).args(args).output().unwrap();
        }
        for warm_up in ["ps-calls", "agent-pid"] {
            fs::remove_file(d.join(warm_up)).unwrap();
        }
        Self { dir }
    }

    /// Replaces the fake `ps` with one that prints exactly `raw` (every byte, no newline added)
    /// on every call.
    fn raw_ps(&self, raw: &str) {
        let d = self.dir.path();
        fs::write(d.join("ps-raw"), raw).unwrap();
        fake(d, "ps", &format!("cat '{}/ps-raw'", d.display()));
    }

    fn path_var(&self) -> String {
        format!("{}:/usr/bin:/bin", self.dir.path().display())
    }

    fn stub(&self, mode: Stub) -> PathBuf {
        let body = match mode {
            Stub::QuitAfter(code) => format!(
                "while [ $# -gt 0 ]; do [ \"$1\" = --perf-quit-after-secs ] && {{ /bin/sleep \"$2\"; exit {code}; }}; shift; done; exit 9"
            ),
            Stub::ExitNow => "exit 0".to_owned(),
            Stub::Hang => "exec /bin/sleep 3600".to_owned(),
            Stub::ExitOnTerm(code) => format!(
                "trap 'kill \"$s\" 2>/dev/null; exit {code}' TERM; /bin/sleep 3600 & s=$!; wait \"$s\""
            ),
        };
        fake(self.dir.path(), "stub-agent", &body)
    }

    /// Makes the fakes send TERM to the measured pid at `term`.
    fn term_on(&self, term: Term) {
        let word = match term {
            Term::OnPs(call) => format!("ps {call}"),
            Term::OnReport => "report".to_owned(),
        };
        fs::write(self.dir.path().join("term-on"), word + "\n").unwrap();
    }

    fn ps_calls(&self) -> Vec<String> {
        fs::read_to_string(self.dir.path().join("ps-calls"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// Runs the script with `args`, the settle and window given, `PATH` = the fakes first.
    fn run(&self, args: &[&str], settle: &str, window: &str) -> Output {
        Command::new("/bin/bash")
            .arg(script("app-perf.sh"))
            .args(args)
            .env("PATH", self.path_var())
            .env("PERF_SETTLE_SECS", settle)
            .env("PERF_WINDOW_SECS", window)
            .env_remove("OCUI_PERF_SELFTEST_BUSY")
            .output()
            .unwrap()
    }
}

/// Runs each case on its own thread (each run waits several seconds) and returns the results in
/// order.
fn parallel<T: Send, R: Send>(cases: Vec<T>, f: impl Fn(T) -> R + Sync) -> Vec<R> {
    std::thread::scope(|s| {
        let handles: Vec<_> = cases
            .into_iter()
            .map(|c| {
                let f = &f;
                s.spawn(move || f(c))
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    })
}

#[test]
fn perf_passes_and_prints_the_report() {
    let fakes = Fakes::new("Aqua", &["20480 0.1"]);
    let stub = fakes.stub(Stub::QuitAfter(0));
    let out = fakes.run(&[stub.to_str().unwrap()], "1", "2");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        "perf: idle Agent, 2 samples after a 1 s settle\n\
         perf: RSS peak 20.0 MB, mean 20.0 MB (budget: peak < 30 MB)\n\
         perf: CPU mean 0.10 %, max 0.10 % (budget: mean <= 0.5 %)\n\
         perf: PASS\n",
    );
}

#[test]
fn perf_budget_boundaries() {
    // ps lines, window, exit, the last report line, a fragment of the CPU line
    let cases: Vec<(&[&str], &str, i32, &str, &str)> = vec![
        (&["30719 0.0"], "2", 0, "perf: PASS", "mean 0.00 %"),
        (
            &["30720 0.0"],
            "2",
            1,
            "perf: FAIL (RSS over budget)",
            "mean 0.00 %",
        ),
        (
            &["100 0.5"],
            "2",
            0,
            "perf: PASS",
            "mean 0.50 %, max 0.50 %",
        ),
        (
            &["100 0.51"],
            "2",
            1,
            "perf: FAIL (CPU over budget)",
            "mean 0.51 %",
        ),
        (
            &["100 0.0", "100 1.5", "100 0.0"],
            "3",
            0,
            "perf: PASS",
            "mean 0.50 %, max 1.50 %",
        ),
        (
            &["100 0.0", "100 1.51", "100 0.0"],
            "3",
            1,
            "perf: FAIL (CPU over budget)",
            "max 1.51 %",
        ),
        (
            &["30720 0.6"],
            "2",
            1,
            "perf: FAIL (RSS and CPU over budget)",
            "mean 0.60 %",
        ),
    ];
    let results = parallel(cases, |(ps, window, code, last, cpu)| {
        let fakes = Fakes::new("Aqua", ps);
        let stub = fakes.stub(Stub::QuitAfter(0));
        let out = fakes.run(&[stub.to_str().unwrap()], "1", window);
        (ps, code, last, cpu, out)
    });
    for (ps, code, last, cpu, out) in results {
        let stdout = text(&out.stdout);
        assert_eq!(
            out.status.code(),
            Some(code),
            "{ps:?}: {stdout}{}",
            text(&out.stderr)
        );
        assert_eq!(stdout.lines().last(), Some(last), "{ps:?}: {stdout}");
        let cpu_line = stdout.lines().nth(2).unwrap();
        assert!(cpu_line.contains(cpu), "{ps:?}: {cpu_line}");
    }
}

/// Spikes during the settle are never seen: ps is first called after it, once per window second.
#[test]
fn perf_samples_only_the_window() {
    let fakes = Fakes::new("Aqua", &["100 0.0"]);
    let stub = fakes.stub(Stub::QuitAfter(0));
    let out = fakes.run(&[stub.to_str().unwrap()], "2", "3");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let calls = fakes.ps_calls();
    assert_eq!(calls.len(), 3, "{calls:?}");
    for call in &calls {
        let words: Vec<&str> = call.split_whitespace().collect();
        assert_eq!(words[..4], ["LC_ALL=C", "-o", "rss=,%cpu=", "-p"], "{call}");
        assert!(
            words[4].parse::<u32>().is_ok() && words.len() == 5,
            "{call}"
        );
    }
}

#[test]
fn perf_refuses_unreadable_samples() {
    let cases = vec![
        "abc 0.1",
        "",
        "1 2 3",
        "20000 0,5",
        "20000 0.123",
        "20000",
        "-1 0.1",
        "1234567890 0.1",
    ];
    let results = parallel(cases, |line| {
        let fakes = Fakes::new("Aqua", &[line]);
        let stub = fakes.stub(Stub::QuitAfter(0));
        (line, fakes.run(&[stub.to_str().unwrap()], "1", "1"))
    });
    for (line, out) in results {
        let err = text(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "{line:?}: {err}");
        assert!(err.contains("cannot read ps output"), "{line:?}: {err}");
    }
}

/// Review r1 F1: the whole `ps` output is read, not its first line. Only the characters 0-9, '.'
/// and ' ' pass (trailing newlines are dropped by the command substitution); any other byte is
/// refused before the two-field split, including a byte this test picks (BEL, `\u{7}`).
#[test]
fn perf_reads_the_whole_ps_output() {
    let refused = vec![
        "20480 0.1\n99999 99.9\n",
        "20480 0.1\n99999 99.9",
        "\n20480 0.1",
        "20480 0.1\n \n",
        "20480\t0.1",
        "20480 0.1\r",
        "+20480 0.1",
        "20480 0.1%",
        "20480 0.1\u{7}",
        "20480 \u{661}.1",
    ];
    let accepted = vec![
        "20480 0.1",
        "20480 0.1\n",
        "20480 0.1\n\n",
        "  20480   0.1  ",
    ];
    let cases: Vec<(&str, bool)> = refused
        .into_iter()
        .map(|r| (r, false))
        .chain(accepted.into_iter().map(|a| (a, true)))
        .collect();
    let results = parallel(cases, |(raw, ok)| {
        let fakes = Fakes::new("Aqua", &["100 0.0"]);
        fakes.raw_ps(raw);
        let stub = fakes.stub(Stub::QuitAfter(0));
        (raw, ok, fakes.run(&[stub.to_str().unwrap()], "1", "2"))
    });
    for (raw, ok, out) in results {
        let (stdout, err) = (text(&out.stdout), text(&out.stderr));
        if ok {
            assert_eq!(out.status.code(), Some(0), "{raw:?}: {stdout}{err}");
            assert!(stdout.contains("RSS peak 20.0 MB"), "{raw:?}: {stdout}");
            assert_eq!(stdout.lines().last(), Some("perf: PASS"), "{raw:?}");
        } else {
            assert_eq!(out.status.code(), Some(2), "{raw:?}: {stdout}{err}");
            assert!(err.contains("cannot read ps output"), "{raw:?}: {err}");
            assert!(!stdout.contains("perf: PASS"), "{raw:?}: {stdout}");
        }
    }
}

/// The reviewer's r1 probe, as written: a `ps` printing an in-budget line and then an over-budget
/// one used to give `perf: PASS`, exit 0.
#[test]
fn perf_refuses_a_second_ps_line() {
    let fakes = Fakes::new("Aqua", &["100 0.0"]);
    fakes.raw_ps("20480 0.1\n99999 99.9\n");
    let stub = fakes.stub(Stub::QuitAfter(0));
    let out = fakes.run(&[stub.to_str().unwrap()], "1", "2");
    let err = text(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{err}");
    assert!(
        err.contains("perf: cannot read ps output '20480 0.1\n99999 99.9'"),
        "{err}"
    );
    assert_eq!(text(&out.stdout), "");
}

#[test]
fn perf_refuses_bad_settings() {
    let fakes = Fakes::new("Aqua", &["100 0.0"]);
    for name in ["PERF_SETTLE_SECS", "PERF_WINDOW_SECS"] {
        for bad in [
            "0", "601", "abc", "", "-1", "1.5", "1000", "5\n", "\n5", "5\n6",
        ] {
            let (settle, window) = if name == "PERF_SETTLE_SECS" {
                (bad, "1")
            } else {
                ("1", bad)
            };
            let out = fakes.run(&["/nonexistent-agent"], settle, window);
            let err = text(&out.stderr);
            assert_eq!(out.status.code(), Some(2), "{name}={bad:?}: {err}");
            assert!(
                err.contains(&format!("{name}={bad} is not a whole number 1..600")),
                "{name}={bad:?}: {err}"
            );
        }
        // The edges pass this check: the run goes on to the agent path, which is refused.
        for good in ["1", "600", "060"] {
            let (settle, window) = if name == "PERF_SETTLE_SECS" {
                (good, "1")
            } else {
                ("1", good)
            };
            let out = fakes.run(&["/nonexistent-agent"], settle, window);
            let err = text(&out.stderr);
            assert_eq!(out.status.code(), Some(2), "{name}={good}: {err}");
            assert!(
                err.contains("/nonexistent-agent is not an executable"),
                "{name}={good}: {err}"
            );
        }
    }
}

#[test]
fn perf_needs_a_gui_session() {
    for session in [
        "Background",
        "aqua",
        "Aqua ",
        "",
        "TestOnlySession",
        "StandardIO",
    ] {
        let fakes = Fakes::new(session, &["100 0.0"]);
        for args in [&["--session-check"][..], &["/bin/sleep"]] {
            let out = fakes.run(args, "1", "1");
            let err = text(&out.stderr);
            assert_eq!(out.status.code(), Some(2), "{session:?} {args:?}: {err}");
            assert!(
                err.contains("needs a logged-in GUI session"),
                "{session:?}: {err}"
            );
        }
    }
    // launchctl failing is not a GUI session either.
    let fakes = Fakes::new("Aqua", &["100 0.0"]);
    fake(fakes.dir.path(), "launchctl", "echo Aqua; exit 1");
    let out = fakes.run(&["--session-check"], "1", "1");
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("needs a logged-in GUI session"));
    // Exactly `Aqua` passes.
    let fakes = Fakes::new("Aqua", &["100 0.0"]);
    let out = fakes.run(&["--session-check"], "1", "1");
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "");
}

/// Usage and setup errors, and each way the stub Agent can end (closed list): exits at once
/// (during the settle), on the first sample, on the last sample (status 0 and 3), after the window
/// before Quit is due (status 0 and 3), hangs, quits with status 3 — run in parallel, each with its
/// own fakes.
#[test]
fn perf_setup_errors() {
    let usage = Fakes::new("Aqua", &["100 0.0"]);
    for args in [&[][..], &["--session-check", "extra"]] {
        let out = usage.run(args, "1", "1");
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(text(&out.stderr).contains("usage:"), "{args:?}");
    }
    let dir = usage.dir.path().to_str().unwrap().to_owned();
    let out = usage.run(&[&dir], "1", "1");
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("is not an executable"));

    let cases = stub_end_cases();
    let results = parallel(cases, |case| {
        let fakes = Fakes::new("Aqua", &["100 0.0"]);
        let stub = fakes.stub(case.mode);
        if let Some(term) = case.term {
            fakes.term_on(term);
        }
        let started = Instant::now();
        let out = fakes.run(&[stub.to_str().unwrap()], case.settle, case.window);
        (case, out, started.elapsed(), fakes.ps_calls().len())
    });
    // Every case is checked and every miss reported, so one run shows all failing cases.
    let misses: Vec<String> = results
        .into_iter()
        .enumerate()
        .flat_map(|(i, (case, out, elapsed, ps_calls))| {
            case_misses(i, &case, &out, elapsed, ps_calls)
        })
        .collect();
    assert!(misses.is_empty(), "{}", misses.join("\n"));
}

/// The message of an Agent that exited before Quit was due.
const EXITED: &str = "the agent exited during the measurement";

/// The stub-Agent cases of `perf_setup_errors`, in the order its doc lists them.
fn stub_end_cases() -> Vec<Case> {
    // An Agent that exits before Quit is due: exit 2 with `EXITED`.
    let exited = |mode, term, settle, window, ps_calls, no_report| Case {
        mode,
        term,
        settle,
        window,
        message: EXITED,
        ps_calls: Some(ps_calls),
        max_secs: None,
        no_report,
    };
    let quit_case = |mode, message| Case {
        mode,
        term: None,
        settle: "3",
        window: "1",
        message,
        ps_calls: None,
        max_secs: None,
        no_report: false,
    };
    vec![
        // T1: exits at once, so during the settle: caught then, with no sample taken.
        Case {
            max_secs: Some(30),
            ..exited(Stub::ExitNow, None, "30", "1", 0, true)
        },
        // T2: exits on the first of three samples.
        exited(Stub::ExitOnTerm(0), Some(Term::OnPs(1)), "1", "3", 1, true),
        // T3, T4: exits on the last sample, after the old script's last look, status 0 and 3.
        exited(Stub::ExitOnTerm(0), Some(Term::OnPs(3)), "1", "3", 3, true),
        exited(Stub::ExitOnTerm(3), Some(Term::OnPs(3)), "1", "3", 3, true),
        // T5: ignores Quit; quits with status 3 on time.
        quit_case(Stub::Hang, "the agent did not quit through Quit"),
        quit_case(Stub::QuitAfter(3), "the agent exited with status 3"),
        // T15, T16: exits after the window (on the report's first `awk`), before Quit is due,
        // status 0 and 3.
        exited(
            Stub::ExitOnTerm(0),
            Some(Term::OnReport),
            "1",
            "1",
            1,
            false,
        ),
        exited(
            Stub::ExitOnTerm(3),
            Some(Term::OnReport),
            "1",
            "1",
            1,
            false,
        ),
    ]
}

/// What case `i` got wrong, one line per failed check (empty when it passed).
fn case_misses(
    i: usize,
    case: &Case,
    out: &Output,
    elapsed: Duration,
    ps_calls: usize,
) -> Vec<String> {
    let message = case.message;
    let err = text(&out.stderr);
    let stdout = text(&out.stdout);
    let report = stdout.contains("perf: PASS") || stdout.contains("perf: FAIL");
    let checks = [
        (out.status.code() == Some(2), "exit 2"),
        (err.contains(message), "the message"),
        (
            message != EXITED || !err.contains("exited with status"),
            "no \"exited with status\"",
        ),
        (case.ps_calls.is_none_or(|n| n == ps_calls), "ps calls"),
        (
            case.max_secs
                .is_none_or(|secs| elapsed < Duration::from_secs(secs)),
            "elapsed",
        ),
        (!case.no_report || !report, "no report"),
    ];
    checks
        .into_iter()
        .filter(|(ok, _)| !ok)
        .map(|(_, what)| {
            format!(
                "case {i} ({message}): {what}: code {:?}, ps calls {ps_calls}, {elapsed:?}, stderr {err:?}, stdout {stdout:?}",
                out.status.code()
            )
        })
        .collect()
}

/// One `perf_setup_errors` case: the stub, when the fake `ps` TERMs it, the settings, and what
/// the run must show.
struct Case {
    mode: Stub,
    term: Option<Term>,
    settle: &'static str,
    window: &'static str,
    message: &'static str,
    ps_calls: Option<usize>,
    max_secs: Option<u64>,
    no_report: bool,
}

/// Runs the script on the real (test-build) Agent: temp `HOME`, a Mach service nothing serves.
fn run_real_agent(busy: bool, settle: &str, window: &str) -> Output {
    let home = tempfile::tempdir().unwrap();
    let fakes = Fakes::new("Aqua", &[]);
    // The real ps, behind the fake launchctl only.
    fs::remove_file(fakes.dir.path().join("ps")).unwrap();
    let mut cmd = Command::new("/bin/bash");
    cmd.arg(script("app-perf.sh"))
        .arg(env!("CARGO_BIN_EXE_agent"))
        .arg("--test-mach-service")
        .arg(format!(
            "{}.test.absent.{}",
            ocui_core::BUNDLE_ID,
            std::process::id()
        ))
        .env("HOME", home.path())
        .env("PATH", fakes.path_var())
        .env("PERF_SETTLE_SECS", settle)
        .env("PERF_WINDOW_SECS", window)
        .env_remove("OCUI_PERF_SELFTEST_BUSY");
    if busy {
        cmd.env("OCUI_PERF_SELFTEST_BUSY", "1");
    }
    cmd.output().unwrap()
}

/// The report's `CPU mean <a> %` value.
fn cpu_mean(stdout: &str) -> f64 {
    let line = stdout
        .lines()
        .find(|l| l.starts_with("perf: CPU mean "))
        .unwrap_or_else(|| panic!("no CPU line: {stdout}"));
    line["perf: CPU mean ".len()..]
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

/// AC4 red path: the busy loop makes the script exit 1 for CPU (the debug build's RSS is not the
/// budget, so either CPU reason line passes; the CPU value proves the busy loop ran).
#[cfg(feature = "perf-selftest")]
#[test]
fn perf_fails_on_the_busy_agent() {
    let out = run_real_agent(true, "2", "3");
    let stdout = text(&out.stdout);
    assert_eq!(out.status.code(), Some(1), "{stdout}{}", text(&out.stderr));
    let last = stdout.lines().last().unwrap();
    assert!(
        last == "perf: FAIL (CPU over budget)" || last == "perf: FAIL (RSS and CPU over budget)",
        "{stdout}"
    );
    assert!(cpu_mean(&stdout) > 0.50, "{stdout}");
}

/// The control: the same debug Agent without the busy variable stays within the CPU budget (its
/// RSS and the exit code are not asserted: a debug build's RSS is not the release budget).
/// The settle is `make perf`'s default, 30 s (KF-021, task 047): `ps`'s `%cpu` is a decaying
/// average, so after a 5 s settle it can still carry the debug Agent's start-up work (seen: 2.03 %
/// on the GitHub macOS runner under the full suite's load; 1.07 % on a 12-core Mac alone, 0.00 %
/// there after 15 s).
#[test]
fn perf_idle_debug_agent_cpu_within_budget() {
    let out = run_real_agent(false, "30", "3");
    let stdout = text(&out.stdout);
    assert!(
        matches!(out.status.code(), Some(0 | 1)),
        "{stdout}{}",
        text(&out.stderr)
    );
    assert!(cpu_mean(&stdout) <= 0.50, "{stdout}");
}

/// D1: `--perf-quit-after-secs 1` quits through the Quit path with status 0.
#[test]
fn agent_quits_after_perf_quit_after_secs() {
    let home = tempfile::tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_agent"))
        .env("HOME", home.path())
        .args(["--perf-quit-after-secs", "1", "--test-mach-service"])
        .arg(format!(
            "{}.test.absent.{}",
            ocui_core::BUNDLE_ID,
            std::process::id()
        ))
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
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
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "");
}

/// `make` in the repo with `args`, without the parent's make variables.
fn make(args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new("make");
    cmd.current_dir(repo()).args(args);
    for var in MAKE_ENV_VARS {
        cmd.env_remove(var);
    }
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output().unwrap()
}

#[test]
fn make_perf_over_ssh_exits_2_without_building() {
    let fakes = Fakes::new("Background", &[]);
    let marker = fakes.dir.path().join("cargo-called");
    fake(
        fakes.dir.path(),
        "cargo",
        &format!("echo \"$*\" >> '{}'", marker.display()),
    );
    let home = tempfile::tempdir().unwrap();
    let out = make(
        &["-s", "perf"],
        &[
            ("PATH", &fakes.path_var()),
            ("HOME", home.path().to_str().unwrap()),
        ],
    );
    let err = text(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{err}");
    assert!(err.contains("needs a logged-in GUI session"), "{err}");
    assert!(!marker.exists(), "cargo ran");
}

/// F3: the recipe clears the test settings, whether exported or given on make's command line.
#[test]
fn make_perf_clears_the_test_knobs() {
    let out = make(
        &["-n", "perf", "PERF_WINDOW_SECS=3"],
        &[("PERF_SETTLE_SECS", "2")],
    );
    let stdout = text(&out.stdout);
    let line = stdout
        .lines()
        .find(|l| l.contains("app-perf.sh") && !l.contains("--session-check"))
        .unwrap_or_else(|| panic!("no measurement line: {stdout}"));
    let words: Vec<&str> = line.split_whitespace().collect();
    assert_eq!(
        words[..7],
        [
            "env",
            "-u",
            "PERF_SETTLE_SECS",
            "-u",
            "PERF_WINDOW_SECS",
            "bash",
            "scripts/app-perf.sh"
        ],
        "{line}"
    );
}

#[test]
fn make_help_lists_perf_and_check_does_not_run_it() {
    let help = make(&["help"], &[]);
    assert_eq!(help.status.code(), Some(0));
    let names: Vec<String> = text(&help.stdout)
        .lines()
        .filter_map(|l| l.split_whitespace().next().map(str::to_owned))
        .collect();
    assert!(names.iter().any(|n| n == "perf"), "{names:?}");

    let check = make(&["-n", "check"], &[]);
    let stdout = text(&check.stdout);
    let line = stdout
        .lines()
        .find(|l| l.contains("heavy-lock.sh run --app app check --"))
        .unwrap_or_else(|| panic!("no check line: {stdout}"));
    let words: Vec<&str> = line.split_whitespace().collect();
    let at = words
        .iter()
        .position(|w| *w == "--output-sync=target")
        .unwrap();
    let steps = &words[at + 1..];
    assert_eq!(
        steps,
        [
            "fmt-check",
            "lint",
            "typecheck",
            "test",
            "security",
            "helper-imports"
        ],
        "{line}"
    );
    assert!(!steps.contains(&"perf"), "{line}");
}

#[test]
fn typecheck_runs_the_x86_step() {
    let out = make(&["-n", "typecheck"], &[]);
    let stdout = text(&out.stdout);
    assert!(
        stdout
            .lines()
            .any(|l| l.split_whitespace().collect::<Vec<_>>() == ["bash", "scripts/check-x86.sh"]),
        "{stdout}"
    );
}

/// A crate with its own `[workspace]` and lock file in `dir`; `planted` calls an arm64-only item
/// unconditionally.
fn planted_crate(dir: &Path, planted: bool) -> PathBuf {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"planted\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n",
    )
    .unwrap();
    let main = if planted {
        "#[cfg(target_arch = \"aarch64\")]\nfn only_arm() {}\n\nfn main() {\n    only_arm();\n}\n"
    } else {
        "fn main() {}\n"
    };
    fs::write(dir.join("src/main.rs"), main).unwrap();
    let manifest = dir.join("Cargo.toml");
    let out = Command::new("cargo")
        .current_dir(repo())
        .args(["generate-lockfile", "--offline", "--manifest-path"])
        .arg(&manifest)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text(&out.stderr));
    manifest
}

fn check_x86(args: &[&str], path: Option<&str>) -> Output {
    let mut cmd = Command::new("/bin/bash");
    cmd.current_dir(repo())
        .arg(script("check-x86.sh"))
        .args(args);
    if let Some(path) = path {
        cmd.env("PATH", path);
    }
    cmd.output().unwrap()
}

/// AC3: code that compiles on `arm64` but not on `x86_64` fails the step.
#[test]
fn x86_step_fails_on_arm64_only_code() {
    let dir = tempfile::tempdir().unwrap();
    let manifest = planted_crate(&dir.path().join("planted"), true);
    let m = manifest.to_str().unwrap();
    let out = check_x86(&["--manifest-path", m], None);
    let err = text(&out.stderr);
    assert_ne!(out.status.code(), Some(0), "{err}");
    assert!(err.contains("cannot find function `only_arm`"), "{err}");
    if cfg!(target_arch = "aarch64") {
        let host = Command::new("cargo")
            .current_dir(repo())
            .args(["check", "--locked", "--manifest-path", m])
            .output()
            .unwrap();
        assert!(host.status.success(), "{}", text(&host.stderr));
    }
    let clean = planted_crate(&dir.path().join("clean"), false);
    let out = check_x86(&["--manifest-path", clean.to_str().unwrap()], None);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
}

#[test]
fn check_x86_refuses_unknown_args() {
    for args in [
        &["--foo"][..],
        &["--manifest-path"],
        &["--manifest-path", ""],
        &[
            "--manifest-path",
            "a/Cargo.toml",
            "--manifest-path",
            "b/Cargo.toml",
        ],
        &["--target", "x86_64-apple-darwin"],
    ] {
        let out = check_x86(args, None);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(text(&out.stderr).starts_with("usage:"), "{args:?}");
    }
}

/// F1: the target check passes only on rustup exit 0 and a line exactly `x86_64-apple-darwin`.
#[test]
fn check_x86_names_host_tools_when_target_missing() {
    // fake rustup body (None: no rustup on PATH), whether cargo runs, the fake cargo's exit
    let cases: [(Option<&str>, bool, i32); 7] = [
        (Some("echo aarch64-apple-darwin"), false, 0),
        (Some("echo x86_64-apple-darwin-TestOnly"), false, 0),
        (Some("echo 'x86_64-apple-darwin '"), false, 0),
        (Some("echo x86_64-apple-darwin; exit 1"), false, 0),
        (None, false, 0),
        (
            Some("printf 'aarch64-apple-darwin\\nx86_64-apple-darwin\\n'"),
            true,
            0,
        ),
        (
            Some("printf 'aarch64-apple-darwin\\nx86_64-apple-darwin\\n'"),
            true,
            7,
        ),
    ];
    for (rustup, runs, cargo_exit) in cases {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("cargo-args");
        fake(
            dir.path(),
            "cargo",
            &format!("echo \"$*\" > '{}'; exit {cargo_exit}", marker.display()),
        );
        if let Some(body) = rustup {
            fake(dir.path(), "rustup", body);
        }
        let path = format!("{}:/usr/bin:/bin", dir.path().display());
        let out = check_x86(&[], Some(&path));
        let err = text(&out.stderr);
        if runs {
            assert_eq!(out.status.code(), Some(cargo_exit), "{rustup:?}: {err}");
            let args = fs::read_to_string(&marker).unwrap();
            assert!(
                args.contains("check --workspace --all-targets --all-features --locked --target x86_64-apple-darwin"),
                "{args}"
            );
        } else {
            assert_eq!(out.status.code(), Some(2), "{rustup:?}: {err}");
            assert!(err.contains("run make host-tools"), "{rustup:?}: {err}");
            assert!(!marker.exists(), "{rustup:?}: cargo ran");
        }
    }
}
