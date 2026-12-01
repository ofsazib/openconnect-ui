//! Test launchd jobs (task 030.01): a program run by launchd in the login session's
//! `gui/<uid>` domain (else `user/<uid>`) with one `MachServices` name, so the Helper's XPC
//! listener and its clients can be tested across processes. [`LaunchdJob`]'s `Drop` boots the job
//! out. Each job's label and service name is `<bundle id>.test.<pid>.<n>`; [`LaunchdJob::start`]
//! first boots out every job of that prefix whose `<pid>` is no longer running (a test process
//! killed with SIGKILL leaves its job until then). Task 030.02: [`LaunchdJob::start_with`] adds
//! environment variables and a working directory ([`JobOptions`]); [`LaunchdJob::stdout`],
//! [`LaunchdJob::pid`] and [`LaunchdJob::last_exit`] read the job's output file and its
//! `launchctl print` state.

#![allow(
    clippy::panic,
    reason = "test support: a failed setup is a failed test"
)]

use std::ffi::OsStr;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use tempfile::TempDir;

/// A unique test service name for this process: `<bundle_id>.test.<pid>.<n>`.
#[must_use]
pub fn unique_service(bundle_id: &str) -> String {
    static N: AtomicU32 = AtomicU32::new(0);
    format!(
        "{bundle_id}.test.{}.{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    )
}

fn launchctl(args: &[&str]) -> std::process::Output {
    Command::new("/bin/launchctl")
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("launchctl {args:?}: {e}"))
}

fn uid() -> String {
    let out = Command::new("/usr/bin/id")
        .arg("-u")
        .output()
        .unwrap_or_else(|e| panic!("id -u: {e}"));
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// The launchd domain for test jobs: `gui/<uid>`, else `user/<uid>`.
///
/// # Panics
/// When neither exists (no login session): task 030.01 Known limit 11.
#[must_use]
pub fn domain() -> String {
    let uid = uid();
    for d in [format!("gui/{uid}"), format!("user/{uid}")] {
        if launchctl(&["print", &d]).status.success() {
            return d;
        }
    }
    panic!("no gui/{uid} or user/{uid} launchd domain: the XPC tests need a login session");
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Boots out every test job of `<bundle_id>.test.` whose pid is not running.
fn sweep(domain: &str, bundle_id: &str) {
    let out = launchctl(&["list"]);
    let prefix = format!("{bundle_id}.test.");
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let Some(label) = line.split_whitespace().last() else {
            continue;
        };
        let Some(rest) = label.strip_prefix(&prefix) else {
            continue;
        };
        let Some(pid) = rest.split('.').next() else {
            continue;
        };
        let alive = Command::new("/bin/kill")
            .args(["-0", pid])
            .status()
            .is_ok_and(|s| s.success());
        if !alive {
            let _ = launchctl(&["bootout", &format!("{domain}/{label}")]);
        }
    }
}

/// What [`LaunchdJob::start_with`] adds to a job.
#[derive(Debug, Default, Clone, Copy)]
pub struct JobOptions<'a> {
    /// Started at once, else on demand (the first message to its service).
    pub run_at_load: bool,
    /// Extra `EnvironmentVariables` entries.
    pub env: &'a [(&'a str, &'a OsStr)],
    /// The job's `WorkingDirectory`.
    pub cwd: Option<&'a Path>,
}

/// How a job's last process ended (closed list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobExit {
    /// It exited with this code.
    Code(i32),
    /// A signal ended it (launchd's description, e.g. `Killed: 9`).
    Signal(String),
    /// launchd reports no exit yet.
    Never,
}

/// One test launchd job.
pub struct LaunchdJob {
    label: String,
    domain: String,
    dir: TempDir,
}

impl LaunchdJob {
    /// Bootstraps `program args…` as a job whose label and only `MachServices` name is `service`;
    /// `run_at_load`: started at once, else on demand (the first message to `service`). Its
    /// stdout and stderr go to files in the job's temp dir; `LLVM_PROFILE_FILE` is passed on when
    /// set (coverage runs).
    ///
    /// # Panics
    /// When `launchctl bootstrap` fails.
    #[must_use]
    pub fn start<S: AsRef<OsStr>>(
        bundle_id: &str,
        program: &Path,
        args: &[S],
        service: &str,
        run_at_load: bool,
    ) -> LaunchdJob {
        Self::start_with(
            bundle_id,
            program,
            args,
            service,
            &JobOptions {
                run_at_load,
                ..JobOptions::default()
            },
        )
    }

    /// [`LaunchdJob::start`] with `options`: `env` goes into the job's `EnvironmentVariables`
    /// (after `LLVM_PROFILE_FILE`), `cwd` is its `WorkingDirectory`.
    ///
    /// # Panics
    /// When `launchctl bootstrap` fails.
    #[must_use]
    pub fn start_with<S: AsRef<OsStr>>(
        bundle_id: &str,
        program: &Path,
        args: &[S],
        service: &str,
        options: &JobOptions<'_>,
    ) -> LaunchdJob {
        let run_at_load = options.run_at_load;
        let domain = domain();
        sweep(&domain, bundle_id);
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("temp dir: {e}"));
        let mut program_args = format!("<string>{}</string>", xml(&program.to_string_lossy()));
        for arg in args {
            let _ = write!(
                program_args,
                "<string>{}</string>",
                xml(&arg.as_ref().to_string_lossy())
            );
        }
        let mut vars = String::new();
        if let Some(v) = std::env::var_os("LLVM_PROFILE_FILE") {
            let _ = write!(
                vars,
                "<key>LLVM_PROFILE_FILE</key><string>{}</string>",
                xml(&v.to_string_lossy())
            );
        }
        for (k, v) in options.env {
            let _ = write!(
                vars,
                "<key>{}</key><string>{}</string>",
                xml(k),
                xml(&v.to_string_lossy())
            );
        }
        let mut env = String::new();
        if !vars.is_empty() {
            let _ = write!(env, "<key>EnvironmentVariables</key><dict>{vars}</dict>");
        }
        if let Some(cwd) = options.cwd {
            let _ = write!(
                env,
                "<key>WorkingDirectory</key><string>{}</string>",
                xml(&cwd.to_string_lossy())
            );
        }
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>{label}</string>
<key>ProgramArguments</key><array>{program_args}</array>
<key>MachServices</key><dict><key>{label}</key><true/></dict>
<key>StandardOutPath</key><string>{out}</string>
<key>StandardErrorPath</key><string>{err}</string>
<key>RunAtLoad</key><{run}/>
{env}
</dict></plist>
"#,
            label = xml(service),
            out = xml(&dir.path().join("stdout").to_string_lossy()),
            err = xml(&dir.path().join("stderr").to_string_lossy()),
            run = if run_at_load { "true" } else { "false" },
        );
        let path = dir.path().join("job.plist");
        std::fs::write(&path, plist).unwrap_or_else(|e| panic!("plist: {e}"));
        let out = launchctl(&["bootstrap", &domain, &path.to_string_lossy()]);
        assert!(
            out.status.success(),
            "launchctl bootstrap {domain}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        LaunchdJob {
            label: service.to_owned(),
            domain,
            dir,
        }
    }

    /// `<domain>/<label>`.
    #[must_use]
    pub fn target(&self) -> String {
        format!("{}/{}", self.domain, self.label)
    }

    /// Whether launchd reports the job's process running.
    #[must_use]
    pub fn is_running(&self) -> bool {
        let out = launchctl(&["print", &self.target()]);
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .any(|l| l.trim() == "state = running")
    }

    /// Waits up to `limit` for [`is_running`](Self::is_running) to be `running`.
    #[must_use]
    pub fn wait_running(&self, running: bool, limit: Duration) -> bool {
        let end = Instant::now() + limit;
        loop {
            if self.is_running() == running {
                return true;
            }
            if Instant::now() > end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// `launchctl kickstart -k`: kills the running process and starts it again.
    ///
    /// # Panics
    /// When `launchctl kickstart` fails.
    pub fn kickstart_kill(&self) {
        let out = launchctl(&["kickstart", "-k", &self.target()]);
        assert!(
            out.status.success(),
            "kickstart: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// The `launchctl print` text of the job (empty when it can't be printed).
    fn print(&self) -> String {
        let out = launchctl(&["print", &self.target()]);
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// The pid launchd reports for the running job (`pid = N`), if any.
    #[must_use]
    pub fn pid(&self) -> Option<u32> {
        self.print()
            .lines()
            .find_map(|l| l.trim().strip_prefix("pid = ")?.trim().parse().ok())
    }

    /// How the job's last process ended (`last exit code = N` or `last terminating signal = …`).
    #[must_use]
    pub fn last_exit(&self) -> JobExit {
        let text = self.print();
        for line in text.lines().map(str::trim) {
            if let Some(sig) = line.strip_prefix("last terminating signal = ") {
                return JobExit::Signal(sig.to_owned());
            }
        }
        for line in text.lines().map(str::trim) {
            if let Some(code) = line.strip_prefix("last exit code = ")
                && let Ok(code) = code.trim().parse()
            {
                return JobExit::Code(code);
            }
        }
        JobExit::Never
    }

    /// Waits up to `limit` for the job to stop running, then returns [`LaunchdJob::last_exit`];
    /// `None` when it is still running at `limit`.
    #[must_use]
    pub fn wait_exit(&self, limit: Duration) -> Option<JobExit> {
        self.wait_running(false, limit).then(|| self.last_exit())
    }

    /// The job's stdout so far.
    #[must_use]
    pub fn stdout(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("stdout")).unwrap_or_default()
    }

    /// Waits up to `wait` for the job's stdout to contain `needle`.
    #[must_use]
    pub fn wait_stdout(&self, needle: &str, wait: Duration) -> bool {
        let end = Instant::now() + wait;
        loop {
            if self.stdout().contains(needle) {
                return true;
            }
            if Instant::now() > end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The job's stderr so far.
    #[must_use]
    pub fn stderr(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("stderr")).unwrap_or_default()
    }

    /// Waits up to `wait` for the job's stderr to contain `needle`.
    #[must_use]
    pub fn wait_stderr(&self, needle: &str, wait: Duration) -> bool {
        let end = Instant::now() + wait;
        loop {
            if self.stderr().contains(needle) {
                return true;
            }
            if Instant::now() > end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// The job's temp dir.
    #[must_use]
    pub fn dir(&self) -> PathBuf {
        self.dir.path().to_path_buf()
    }
}

impl Drop for LaunchdJob {
    fn drop(&mut self) {
        let _ = launchctl(&["bootout", &self.target()]);
    }
}
