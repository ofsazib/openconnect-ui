//! The openconnect child process: spawn, stdin write, signals and wait (task 006).
//!
//! [`spawn`] runs the program of a [`Verified`] handle (the only way to name it) without a shell:
//! an empty environment plus `PATH=`[`TUNNEL_PATH`], working directory `/`, its own process
//! group, stdin/stdout/stderr piped, not killed when the handle drops (so a Helper killed with
//! SIGKILL leaves it running: task 006 Known limit 2). stdout and stderr each go to a drain task
//! that reads to EOF and discards. [`write_secret`] writes the secret and `\n`, then closes stdin.
//! [`RunningChild::signal`] reaches only this child, and only while it is unreaped.

use std::ffi::OsString;
use std::io;
use std::os::unix::process::ExitStatusExt;
use std::process::Stdio;

use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;
use ocui_core::ipc::{ExitKind, Secret};
use ocui_core::redact::ExposeSecret;
use ocui_core::tunnel::Stage;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, ChildStdin, Command};

use super::openconnect::Verified;

/// openconnect's whole environment: this one variable (vpnc-script needs `route` and `ifconfig`
/// from `/sbin` and `/usr/sbin`).
pub const TUNNEL_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

/// Whether a signal was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signalled {
    /// Sent to the child.
    Sent,
    /// The child was already reaped (or the send failed): nothing was sent.
    NoChild,
}

/// The spawned openconnect.
#[derive(Debug)]
pub struct RunningChild {
    child: Child,
}

/// Spawns `verified`'s openconnect with `argv`; returns the child and its stdin.
///
/// # Errors
///
/// The spawn's I/O error, or `BrokenPipe` when a pipe is missing.
pub fn spawn(verified: &Verified, argv: Vec<OsString>) -> io::Result<(RunningChild, ChildStdin)> {
    let mut child = Command::new(verified.openconnect())
        .args(argv)
        .env_clear()
        .env("PATH", TUNNEL_PATH)
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(false)
        .spawn()?;
    if let Some(out) = child.stdout.take() {
        tokio::spawn(drain(out));
    }
    if let Some(err) = child.stderr.take() {
        tokio::spawn(drain(err));
    }
    let stdin = child.stdin.take();
    let running = RunningChild { child };
    match stdin {
        Some(stdin) => Ok((running, stdin)),
        None => Err(io::Error::from(io::ErrorKind::BrokenPipe)),
    }
}

/// Reads to EOF and discards, so a chatty child never blocks on a full pipe.
async fn drain(mut from: impl AsyncRead + Unpin) {
    let mut buf = [0u8; 8192];
    while let Ok(n) = from.read(&mut buf).await {
        if n == 0 {
            break;
        }
    }
}

/// Writes the secret and `\n` to `stdin`, then closes it (drop).
///
/// # Errors
///
/// The write's I/O error (`BrokenPipe` when the child already closed its stdin or exited).
pub async fn write_secret(mut stdin: ChildStdin, secret: &Secret) -> io::Result<()> {
    let bytes = match secret {
        Secret::Password(p) => p.expose_secret().as_bytes(),
        _ => return Err(io::Error::from(io::ErrorKind::InvalidInput)),
    };
    stdin.write_all(bytes).await?;
    stdin.write_all(b"\n").await?;
    stdin.flush().await?;
    drop(stdin);
    Ok(())
}

impl RunningChild {
    /// The child's pid while it is unreaped.
    #[must_use]
    pub fn id(&self) -> Option<u32> {
        self.child.id()
    }

    /// Sends `stage`'s signal (`Int` → SIGINT, `Term` → SIGTERM, `Kill` → SIGKILL) to this child.
    /// `child.id()` is `None` once tokio reaped it, and only [`RunningChild::wait`] reaps, so a pid
    /// that could have been reused is never signalled.
    pub fn signal(&self, stage: Stage) -> Signalled {
        let sig = match stage {
            Stage::Int => Signal::SIGINT,
            Stage::Term => Signal::SIGTERM,
            Stage::Kill => Signal::SIGKILL,
        };
        let Some(pid) = self.child.id().and_then(|p| i32::try_from(p).ok()) else {
            return Signalled::NoChild;
        };
        match kill(Pid::from_raw(pid), sig) {
            Ok(()) => Signalled::Sent,
            Err(_) => Signalled::NoChild,
        }
    }

    /// Waits for the child to exit and reaps it.
    pub async fn wait(&mut self) -> ExitKind {
        match self.child.wait().await {
            Ok(status) => exit_kind(status),
            Err(_) => ExitKind::Other,
        }
    }
}

fn exit_kind(status: std::process::ExitStatus) -> ExitKind {
    match (status.code(), status.signal()) {
        (Some(code), _) => ExitKind::Code(code),
        (None, Some(sig)) => ExitKind::Signal(sig),
        (None, None) => ExitKind::Other,
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use ocui_test_support::fake::{FAKE_WAIT, FakeDir};

    use super::*;
    use crate::platform::openconnect::verify_in;

    fn me() -> u32 {
        nix::unistd::getuid().as_raw()
    }

    async fn ready(fake: &FakeDir, pid: u32) {
        let end = Instant::now() + FAKE_WAIT;
        while !fake.has(pid, "ready") {
            assert!(Instant::now() < end, "never ready");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// T31: once the child is reaped, `signal` sends nothing; a live sentinel process sees none.
    #[tokio::test]
    async fn reaped_child_gets_no_signal() {
        let sentinel_dir = FakeDir::new(&["ignore-int-term"]);
        let sentinel_v = verify_in(&sentinel_dir.pins(), me()).unwrap();
        let (mut sentinel, stdin) = spawn(&sentinel_v, vec![]).unwrap();
        drop(stdin);
        let sentinel_pid = sentinel.id().unwrap();
        ready(&sentinel_dir, sentinel_pid).await;

        let fake = FakeDir::new(&["exit=0"]);
        let v = verify_in(&fake.pins(), me()).unwrap();
        let (mut child, stdin) = spawn(&v, vec![]).unwrap();
        drop(stdin);
        assert_eq!(child.wait().await, ExitKind::Code(0));
        assert_eq!(child.id(), None);
        for stage in [Stage::Int, Stage::Term, Stage::Kill] {
            assert_eq!(child.signal(stage), Signalled::NoChild);
        }
        assert_eq!(sentinel_dir.record(sentinel_pid).signals, "");
        assert_eq!(sentinel.signal(Stage::Int), Signalled::Sent);
        let end = Instant::now() + FAKE_WAIT;
        while sentinel_dir.record(sentinel_pid).signals.is_empty() {
            assert!(
                Instant::now() < end,
                "the sentinel never saw its own signal"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(sentinel_dir.record(sentinel_pid).signals, "INT\n");
        assert_eq!(sentinel.signal(Stage::Kill), Signalled::Sent);
        assert_eq!(sentinel.wait().await, ExitKind::Signal(9));
    }

    /// `write_secret` to a child that exited before reading fails with `BrokenPipe`.
    #[tokio::test]
    async fn write_to_an_exited_child_fails() {
        let fake = FakeDir::new(&["exit-early"]);
        let v = verify_in(&fake.pins(), me()).unwrap();
        let (mut child, stdin) = spawn(&v, vec![]).unwrap();
        // Reaping is fine here: only the read end matters, and it closed with the child.
        assert_eq!(child.wait().await, ExitKind::Code(7));
        let secret = Secret::Password(ocui_core::ipc::WirePassword::parse("pw".into()).unwrap());
        let err = write_secret(stdin, &secret).await.unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::BrokenPipe);
    }
}
