//! A fake openconnect for the Helper's tests (dev-only; never bundled).
//!
//! It runs as `<tmp>/pins/openconnect`, reads its modes from `<tmp>/mode` (one per line) and
//! writes what it saw under `<tmp>/records/`. Modes (closed list): `version-gate`,
//! `version-slow` (`--version` sleeps 7 s, then prints v9.21), `ignore-int`,
//! `ignore-int-term`, `slow-int`, `slow-term`, `exit=<n>`, `segv`, `exit-early`, `chatty`,
//! `output`, `output-gate`, `output-paced`, `orphan`, `hup`, `ignore-hup`, `usr2`. See the task 006 plan, _Fake openconnect_, and the task 007
//! plan: after `ready`, `output` writes `<tmp>/out-stdout` to stdout then `<tmp>/out-stderr` to
//! stderr and records `printed`; `output-gate` does the same once `<tmp>/output-gate` exists;
//! `output-paced` (with either) writes stdout one line at a time, 1 ms apart;
//! `orphan` starts `/bin/sleep 30` holding stdout and stderr and records its pid in `orphan`.
//! Task 014: `hup` records `HUP` on SIGHUP and exits 0 100 ms later; `ignore-hup` records `HUP`
//! and keeps running; `usr2` records `USR2` on SIGUSR2 and keeps running (without these modes
//! the default actions end the fake).
//!
//! stdin (task 018): a reader thread reads stdin to EOF, rewrites `stdin` with every byte so far
//! after each read and writes `stdin-eof` at EOF; `ready` is written once the first line (or
//! EOF) arrived. Prompt modes (task 018): `prompt` prints the bytes of `<tmp>/prompt-<i>` (i = 1,
//! 2, … while the file exists) to stderr with no newline after `ready`, records `prompted-<i>`,
//! then waits for one more stdin line (recording `answered-<i>`) or for the file
//! `<tmp>/prompt-go-<i>`; `prompt-early` prints prompt 1 before reading stdin; `prompt-gate`
//! waits for `<tmp>/prompt-go-0` before prompt 1; `prompt-split` writes each prompt in two writes,
//! split at its middle byte.

#![forbid(unsafe_code)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::too_many_lines,
    reason = "a test fake: a failure is a failed test; main is its one flat script of modes"
)]

use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use tokio::signal::unix::{SignalKind, signal};

fn tmp_root() -> PathBuf {
    // Locates the fake's own temp dir (test-only binary), not a security decision.
    // nosemgrep: rust.lang.security.current-exe.current-exe
    let exe = std::env::current_exe().unwrap();
    // <tmp>/copy/bin/openconnect (task 031) → <tmp>.
    exe.ancestors().nth(3).unwrap().to_path_buf()
}

fn join_nul<I: IntoIterator<Item = OsString>>(items: I) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, item) in items.into_iter().enumerate() {
        if i > 0 {
            out.push(0);
        }
        out.extend_from_slice(item.as_bytes());
    }
    out
}

fn append(path: &Path, line: &str) {
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap();
    f.write_all(line.as_bytes()).unwrap();
    f.sync_all().unwrap();
}

/// Writes `bytes` to `path` through a temp file + rename, so a reader never sees half of it.
fn write_atomic(path: &Path, bytes: &[u8]) {
    let tmp = path.with_extension("part");
    fs::write(&tmp, bytes).unwrap();
    fs::rename(&tmp, path).unwrap();
}

/// stdin as the reader thread sees it: the bytes so far and whether EOF was reached.
type Input = Arc<(Mutex<(Vec<u8>, bool)>, Condvar)>;

/// Starts the stdin reader thread (see the module docs).
fn read_stdin(dir: PathBuf) -> Input {
    let input: Input = Arc::new((Mutex::new((Vec::new(), false)), Condvar::new()));
    let shared = Arc::clone(&input);
    std::thread::spawn(move || {
        let mut stdin = std::io::stdin();
        let mut buf = [0u8; 4096];
        loop {
            let n = stdin.read(&mut buf).unwrap_or(0);
            let (lock, cv) = &*shared;
            let mut g = lock.lock().unwrap();
            if n == 0 {
                write_atomic(&dir.join("stdin"), &g.0);
                write_atomic(&dir.join("stdin-eof"), b"");
                g.1 = true;
                cv.notify_all();
                return;
            }
            g.0.extend_from_slice(&buf[..n]);
            write_atomic(&dir.join("stdin"), &g.0);
            cv.notify_all();
        }
    });
    input
}

/// Waits until stdin holds `lines` lines or reached EOF; `true` for the lines.
fn wait_lines(input: &Input, lines: usize, until_file: Option<&Path>) -> bool {
    let (lock, cv) = &**input;
    let mut g = lock.lock().unwrap();
    loop {
        if g.0.split(|b| *b == b'\n').count() > lines {
            return true;
        }
        if g.1 || until_file.is_some_and(Path::exists) {
            return false;
        }
        g = cv.wait_timeout(g, Duration::from_millis(10)).unwrap().0;
    }
}

fn print_prompt(bytes: &[u8], split: bool) {
    let mut err = std::io::stderr();
    if split && bytes.len() > 1 {
        let mid = bytes.len() / 2;
        err.write_all(&bytes[..mid]).unwrap();
        err.flush().unwrap();
        std::thread::sleep(Duration::from_millis(50));
        err.write_all(&bytes[mid..]).unwrap();
    } else {
        err.write_all(bytes).unwrap();
    }
    err.flush().unwrap();
}

fn wait_file(path: &Path) {
    let end = Instant::now() + Duration::from_secs(10);
    while !path.exists() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn main() {
    let root = tmp_root();
    let records = root.join("records");
    fs::create_dir_all(&records).unwrap();
    let modes: Vec<String> = fs::read_to_string(root.join("mode"))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    let has = |m: &str| modes.iter().any(|x| x == m);
    let pid = std::process::id();
    // Recorded for the test to compare with 005's argv (test-only binary), not a security decision.
    // nosemgrep: rust.lang.security.args-os.args-os
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();

    if args.first().map(OsString::as_os_str) == Some("--version".as_ref()) {
        write_atomic(&records.join(format!("version-{pid}")), b"");
        if has("version-gate") {
            let end = Instant::now() + Duration::from_secs(4);
            while !root.join("gate").exists() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        if has("version-slow") {
            // Past the Helper's 5 s production deadline, well under the tests' 60 s one.
            std::thread::sleep(Duration::from_secs(7));
        }
        println!("OpenConnect version v9.21");
        return;
    }

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let _enter = rt.enter();
    let catch_int =
        has("ignore-int") || has("ignore-int-term") || has("slow-int") || has("slow-term");
    let catch_term = has("ignore-int-term") || has("slow-term");
    let mut sigint = catch_int.then(|| signal(SignalKind::interrupt()).unwrap());
    let mut sigterm = catch_term.then(|| signal(SignalKind::terminate()).unwrap());
    let mut sighup =
        (has("hup") || has("ignore-hup")).then(|| signal(SignalKind::hangup()).unwrap());
    let mut sigusr2 = has("usr2").then(|| signal(SignalKind::user_defined2()).unwrap());

    let dir = records.join(pid.to_string());
    fs::create_dir_all(&dir).unwrap();
    // Recorded for the test to check which program ran (test-only binary), not a security decision.
    // nosemgrep: rust.lang.security.current-exe.current-exe
    let exe = std::env::current_exe().unwrap();
    write_atomic(&dir.join("exe"), exe.as_os_str().as_bytes());
    write_atomic(&dir.join("argv"), &join_nul(args));
    write_atomic(
        &dir.join("env"),
        &join_nul(std::env::vars_os().map(|(k, v)| {
            let mut kv = k;
            kv.push("=");
            kv.push(v);
            kv
        })),
    );
    if has("exit-early") {
        write_atomic(&dir.join("early"), b"");
        std::process::exit(7);
    }
    if has("chatty") {
        let chunk = vec![b'x'; 1024 * 1024];
        std::io::stdout().write_all(&chunk).unwrap();
        std::io::stderr().write_all(&chunk).unwrap();
    }
    let split = has("prompt-split");
    if has("prompt-early")
        && let Ok(bytes) = fs::read(root.join("prompt-1"))
    {
        print_prompt(&bytes, split);
        write_atomic(&dir.join("prompted-1"), b"");
    }
    let input = read_stdin(dir.clone());
    wait_lines(&input, 1, None);
    write_atomic(&dir.join("ready"), b"");
    if has("prompt") {
        let mut lines = 1;
        let mut i = 1;
        while let Ok(bytes) = fs::read(root.join(format!("prompt-{i}"))) {
            if i == 1 && has("prompt-gate") {
                wait_file(&root.join("prompt-go-0"));
            }
            if !(i == 1 && has("prompt-early")) {
                print_prompt(&bytes, split);
                write_atomic(&dir.join(format!("prompted-{i}")), b"");
            }
            let go = root.join(format!("prompt-go-{i}"));
            if wait_lines(&input, lines + 1, Some(&go)) {
                lines += 1;
                write_atomic(&dir.join(format!("answered-{i}")), b"");
            }
            i += 1;
        }
    }

    if has("output-gate") {
        let end = Instant::now() + Duration::from_secs(10);
        while !root.join("output-gate").exists() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    if has("output") || has("output-gate") {
        let out = fs::read(root.join("out-stdout")).unwrap_or_default();
        let err = fs::read(root.join("out-stderr")).unwrap_or_default();
        let mut stdout = std::io::stdout();
        if has("output-paced") {
            for line in out.split_inclusive(|b| *b == b'\n') {
                stdout.write_all(line).unwrap();
                stdout.flush().unwrap();
                std::thread::sleep(Duration::from_millis(1));
            }
        } else {
            stdout.write_all(&out).unwrap();
        }
        stdout.flush().unwrap();
        let mut stderr = std::io::stderr();
        stderr.write_all(&err).unwrap();
        stderr.flush().unwrap();
        write_atomic(&dir.join("printed"), b"");
    }
    if has("orphan") {
        // reason: the orphan must outlive this process (it holds the pipes); the test kills it.
        #[allow(clippy::zombie_processes)]
        let orphan = std::process::Command::new("/bin/sleep")
            .arg("30")
            .stdin(std::process::Stdio::null())
            .spawn()
            .unwrap();
        write_atomic(&dir.join("orphan"), orphan.id().to_string().as_bytes());
    }

    if let Some(code) = modes.iter().find_map(|m| m.strip_prefix("exit=")) {
        std::process::exit(code.parse().unwrap());
    }
    if has("segv") {
        let err = std::process::Command::new("/bin/sh")
            .args(["-c", "kill -SEGV $$"])
            .exec();
        panic!("exec failed: {err}");
    }

    let signals = dir.join("signals");
    rt.block_on(async {
        loop {
            tokio::select! {
                Some(()) = async { match sigint.as_mut() { Some(s) => s.recv().await, None => std::future::pending().await } } => {
                    append(&signals, "INT\n");
                    if has("slow-int") {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        std::process::exit(0);
                    }
                }
                Some(()) = async { match sigterm.as_mut() { Some(s) => s.recv().await, None => std::future::pending().await } } => {
                    append(&signals, "TERM\n");
                    if has("slow-term") {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        std::process::exit(0);
                    }
                }
                Some(()) = async { match sighup.as_mut() { Some(s) => s.recv().await, None => std::future::pending().await } } => {
                    append(&signals, "HUP\n");
                    if has("hup") {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        std::process::exit(0);
                    }
                }
                Some(()) = async { match sigusr2.as_mut() { Some(s) => s.recv().await, None => std::future::pending().await } } => {
                    append(&signals, "USR2\n");
                }
            }
        }
    });
}
