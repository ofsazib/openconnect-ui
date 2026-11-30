//! The kill switch's platform adapter (task 032): runs `/sbin/pfctl` and `/usr/sbin/sysctl`,
//! resolves the server host, lists the interface subnets and reads and writes the state file,
//! behind `ocui_core::killswitch::PfOps`.
//!
//! Spawned programs (closed list, Guard 4): the pfctl program with one of the four
//! `PfCommand` argv shapes, and the sysctl program with exactly `SYSCTL_BOOT_ID`. Each runs
//! with an empty environment, no shell, stdin piped only for `PfCommand::Load` (the rules) and
//! null otherwise; stdout and stderr are kept up to `MAX_STATE_BYTES` each; a run still going at
//! its deadline is killed and reaped.

use std::io::{self, Read as _, Write as _};
use std::net::{IpAddr, ToSocketAddrs as _};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use ocui_core::killswitch::controller::ResolveFailed;
use ocui_core::killswitch::{
    BootId, MAX_STATE_BYTES, PfCommand, PfError, PfOps, PfOutput, Rules, SYSCTL_BOOT_ID,
    StateRead, StateRecord,
};

use super::state_file::StateDir;

/// How often a run is polled for its exit.
const POLL: Duration = Duration::from_millis(10);

/// Why a fixed-argv run failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RunError {
    /// The program could not be started.
    Spawn(io::ErrorKind),
    /// It ran past the deadline; it was killed and reaped.
    TimedOut,
}

/// A finished run: its status and its output (each stream capped).
#[derive(Debug)]
pub(crate) struct Finished {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Reads `r` to EOF, keeping at most `MAX_STATE_BYTES + 1` bytes (one more than the cap, so a
/// caller can tell an over-long output).
fn capped_reader(mut r: impl io::Read + Send + 'static) -> mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut kept = Vec::new();
        let mut buf = [0u8; 1024];
        loop {
            match r.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let room = (MAX_STATE_BYTES + 1).saturating_sub(kept.len());
                    kept.extend_from_slice(&buf[..n.min(room)]);
                }
            }
        }
        let _ = tx.send(kept);
    });
    rx
}

/// Runs `program` with `args`, an empty environment and `stdin` (or a null stdin), until it
/// exits or `deadline` passes (then it is killed and reaped).
pub(crate) fn run_fixed(
    program: &std::path::Path,
    args: &[String],
    stdin: Option<&[u8]>,
    deadline: Instant,
) -> Result<Finished, RunError> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .env_clear()
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| RunError::Spawn(e.kind()))?;
    if let (Some(data), Some(mut pipe)) = (stdin, child.stdin.take()) {
        let data = data.to_vec();
        thread::spawn(move || {
            let _ = pipe.write_all(&data);
        });
    }
    let out = child.stdout.take().map(capped_reader);
    let err = child.stderr.take().map(capped_reader);
    let status = wait_until(&mut child, deadline)?;
    let collect = |rx: Option<mpsc::Receiver<Vec<u8>>>| {
        rx.and_then(|rx| rx.recv_timeout(Duration::from_secs(1)).ok())
            .unwrap_or_default()
    };
    Ok(Finished {
        status,
        stdout: collect(out),
        stderr: collect(err),
    })
}

fn wait_until(child: &mut Child, deadline: Instant) -> Result<ExitStatus, RunError> {
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return Ok(status);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(RunError::TimedOut);
        }
        thread::sleep(POLL);
    }
}

/// Runs pfctl (`program`) with `cmd`'s argv and, for `Load`, `rules` on stdin.
pub(crate) fn run_pfctl(
    program: &std::path::Path,
    cmd: PfCommand,
    rules: Option<&Rules>,
    deadline: Instant,
) -> Result<PfOutput, PfError> {
    let stdin = if cmd.stdin() {
        Some(rules.map_or(&b""[..], |r| r.as_str().as_bytes()))
    } else {
        None
    };
    match run_fixed(program, &cmd.argv(), stdin, deadline) {
        Ok(f) if f.status.success() => Ok(PfOutput {
            stdout: f.stdout,
            stderr: f.stderr,
        }),
        Ok(f) => Err(PfError::Exit(f.status.code())),
        Err(RunError::Spawn(kind)) => Err(PfError::Spawn(kind)),
        Err(RunError::TimedOut) => Err(PfError::TimedOut),
    }
}

/// Runs sysctl (`program`) with exactly [`SYSCTL_BOOT_ID`]: `Some` only for exit 0 and a stdout
/// that is one UUID line ([`BootId::parse`], one trailing `\n` allowed); `None` otherwise.
pub(crate) fn run_boot_id(program: &std::path::Path, deadline: Instant) -> Option<BootId> {
    let args: Vec<String> = SYSCTL_BOOT_ID.iter().map(|s| (*s).to_owned()).collect();
    let f = run_fixed(program, &args, None, deadline).ok()?;
    if !f.status.success() || f.stdout.len() > MAX_STATE_BYTES {
        return None;
    }
    let text = std::str::from_utf8(&f.stdout).ok()?;
    BootId::parse(text.strip_suffix('\n').unwrap_or(text))
}

/// The production (or test-directory) platform.
#[derive(Debug)]
pub(crate) struct PlatformOps {
    pfctl: PathBuf,
    sysctl: PathBuf,
    state: StateDir,
}

impl PlatformOps {
    pub(crate) const fn new(pfctl: PathBuf, sysctl: PathBuf, state: StateDir) -> Self {
        Self {
            pfctl,
            sysctl,
            state,
        }
    }
}

impl PfOps for PlatformOps {
    fn resolve(
        &mut self,
        host: &str,
        port: u16,
        deadline: Instant,
    ) -> Result<Vec<IpAddr>, ResolveFailed> {
        let (tx, rx) = mpsc::channel();
        let host = host.to_owned();
        thread::spawn(move || {
            let r = (host.as_str(), port)
                .to_socket_addrs()
                .map(|it| it.map(|a| a.ip()).collect::<Vec<_>>());
            let _ = tx.send(r);
        });
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(Ok(addrs)) => Ok(addrs),
            _ => Err(ResolveFailed),
        }
    }

    fn lan_ifaces(&mut self, _deadline: Instant) -> Vec<(IpAddr, IpAddr)> {
        super::ifaces::lan_ifaces()
    }

    fn pf(
        &mut self,
        cmd: PfCommand,
        stdin: Option<&Rules>,
        deadline: Instant,
    ) -> Result<PfOutput, PfError> {
        run_pfctl(&self.pfctl, cmd, stdin, deadline)
    }

    fn read_state(&mut self) -> StateRead {
        self.state.read()
    }

    fn write_state(&mut self, record: &StateRecord) -> io::Result<()> {
        self.state.write(record)
    }

    fn delete_state(&mut self) -> io::Result<()> {
        self.state.delete()
    }

    fn boot_id(&mut self, deadline: Instant) -> Option<BootId> {
        run_boot_id(&self.sysctl, deadline)
    }

    fn now(&self) -> Instant {
        Instant::now()
    }
}

#[cfg(test)]
#[path = "pf_tests.rs"]
mod tests;

/// Reads at most `MAX_STATE_BYTES + 1` bytes of `f`.
pub(crate) fn read_capped(f: &mut std::fs::File) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    f.take(u64::try_from(MAX_STATE_BYTES + 1).unwrap_or(u64::MAX))
        .read_to_end(&mut out)?;
    Ok(out)
}
