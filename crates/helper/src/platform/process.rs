//! The openconnect child process: spawn, stdin write, signals and wait (task 006).
//!
//! [`spawn`] runs the program of a [`Verified`] handle (the only way to name it) without a shell:
//! the environment [`apply_tunnel_env`] sets (exactly `PATH=`[`TUNNEL_PATH`] and
//! `STDBUF1=L`, which makes libc line-buffer openconnect's stdout so the `--printcookie` line
//! arrives at once; task 008), working directory `/`, its own process group, stdin/stdout/stderr
//! piped, not killed when the handle drops (so a Helper killed with SIGKILL leaves it running:
//! task 006 Known limit 2). stdout and stderr each go to a drain task that reads to EOF through an
//! [`OutputParser`] of its stream in the run's [`OutputMode`], zeroizes each read chunk after
//! parsing it, and sends the [`Signal`]s it yields,
//! in order, on the channel [`Spawned::signals`] receives; once that receiver is gone it keeps
//! reading and drops them, so the child never blocks on a full pipe. A drain logs only the signal
//! kind and, at EOF, its stream and unrecognized-line count; never line text.
//! [`write_secret`] writes the secret (password or Session cookie) and `\n`, then closes stdin.
//! [`RunningChild::signal`] and [`RunningChild::reconnect`] (task 014) reach only this child, and
//! only while it is unreaped: neither takes a pid.

use std::ffi::OsString;
use std::io;
use std::os::unix::process::ExitStatusExt;
use std::process::Stdio;

use nix::sys::signal::{Signal as OsSignal, kill};
use nix::unistd::Pid;
use ocui_core::ipc::{ExitKind, Secret};
use ocui_core::openconnect::{OutputMode, OutputParser, Signal, Stream};
use ocui_core::redact::ExposeSecret;
use ocui_core::redact::Zeroizing;
use ocui_core::tunnel::Stage;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::mpsc;

use super::openconnect::Verified;

/// openconnect's whole environment: this one variable (vpnc-script needs `route` and `ifconfig`
/// from `/sbin` and `/usr/sbin`).
pub const TUNNEL_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

/// The only other variable openconnect gets: `STDBUF1=L` (libc line-buffers stdout).
pub const TUNNEL_STDBUF: (&str, &str) = ("STDBUF1", "L");

/// Clears `cmd`'s environment and sets exactly `PATH=`[`TUNNEL_PATH`] and [`TUNNEL_STDBUF`]; the
/// one place openconnect's environment is built.
pub fn apply_tunnel_env(cmd: &mut Command) -> &mut Command {
    cmd.env_clear()
        .env("PATH", TUNNEL_PATH)
        .env(TUNNEL_STDBUF.0, TUNNEL_STDBUF.1)
}

/// Whether a signal was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signalled {
    /// Sent to the child.
    Sent,
    /// The child was already reaped (or the send failed): nothing was sent.
    NoChild,
}

/// How many signals the drains queue before a send waits for the actor.
pub const SIGNAL_QUEUE: usize = 16;

/// The spawned openconnect.
#[derive(Debug)]
pub struct RunningChild {
    child: Child,
}

/// What [`spawn`] returns.
#[derive(Debug)]
pub struct Spawned {
    /// The child.
    pub child: RunningChild,
    /// Its stdin, for [`write_secret`].
    pub stdin: ChildStdin,
    /// The signals of its stdout and stderr; ends (`None`) when both drains reached EOF.
    pub signals: mpsc::Receiver<Signal>,
}

/// Spawns `verified`'s openconnect with `argv`; its output is parsed in `mode`.
///
/// # Errors
///
/// The spawn's I/O error, or `BrokenPipe` when a pipe is missing.
pub fn spawn(verified: &Verified, argv: Vec<OsString>, mode: OutputMode) -> io::Result<Spawned> {
    let mut cmd = Command::new(verified.openconnect());
    let mut child = apply_tunnel_env(cmd.args(argv))
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(false)
        .spawn()?;
    let (tx, signals) = mpsc::channel(SIGNAL_QUEUE);
    if let Some(out) = child.stdout.take() {
        tokio::spawn(drain(out, Stream::Stdout, mode, tx.clone()));
    }
    if let Some(err) = child.stderr.take() {
        tokio::spawn(drain(err, Stream::Stderr, mode, tx));
    }
    let stdin = child.stdin.take();
    let running = RunningChild { child };
    match stdin {
        Some(stdin) => Ok(Spawned {
            child: running,
            stdin,
            signals,
        }),
        None => Err(io::Error::from(io::ErrorKind::BrokenPipe)),
    }
}

/// Reads `from` to EOF through the parser of `stream` in `mode` and sends each signal on `tx`.
/// The read buffer is zeroized after each chunk is parsed.
async fn drain(
    mut from: impl AsyncRead + Unpin,
    stream: Stream,
    mode: OutputMode,
    tx: mpsc::Sender<Signal>,
) {
    let mut parser = OutputParser::with_mode(stream, mode);
    let mut tx = Some(tx);
    let mut buf = Zeroizing::new([0u8; 8192]);
    while let Ok(n) = from.read(&mut buf[..]).await {
        if n == 0 {
            break;
        }
        let signals = parser.feed(&buf[..n]);
        ocui_core::redact::Zeroize::zeroize(&mut buf[..n]);
        for signal in signals {
            forward(&mut tx, stream, signal).await;
        }
    }
    if let Some(signal) = parser.finish() {
        forward(&mut tx, stream, signal).await;
    }
    tracing::debug!(
        event = "output_closed",
        stream = stream.as_str(),
        unrecognized_lines = parser.unrecognized_lines()
    );
}

/// Sends `signal`; after the receiver is gone, sends nothing more.
async fn forward(tx: &mut Option<mpsc::Sender<Signal>>, stream: Stream, signal: Signal) {
    if let Some(sender) = tx {
        tracing::debug!(
            event = "openconnect_signal",
            stream = stream.as_str(),
            signal = signal.kind()
        );
        if sender.send(signal).await.is_err() {
            *tx = None;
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
        Secret::Cookie(c) => c.expose_secret().as_bytes(),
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

    /// Sends `stage`'s signal (`Hup` → SIGHUP, `Int` → SIGINT, `Term` → SIGTERM, `Kill` →
    /// SIGKILL) to this child. `child.id()` is `None` once tokio reaped it, and only
    /// [`RunningChild::wait`] reaps, so a pid that could have been reused is never signalled.
    pub fn signal(&self, stage: Stage) -> Signalled {
        let sig = match stage {
            Stage::Hup => OsSignal::SIGHUP,
            Stage::Int => OsSignal::SIGINT,
            Stage::Term => OsSignal::SIGTERM,
            Stage::Kill => OsSignal::SIGKILL,
        };
        self.send(sig)
    }

    /// Sends SIGUSR2 (openconnect: reconnect now) to this child (task 014), under the same rule
    /// as [`RunningChild::signal`].
    pub fn reconnect(&self) -> Signalled {
        self.send(OsSignal::SIGUSR2)
    }

    fn send(&self, sig: OsSignal) -> Signalled {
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
    use crate::platform::openconnect::verify_in_unhurried;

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
        let sentinel_dir = FakeDir::new(&["ignore-int-term", "ignore-hup", "usr2"]);
        let sentinel_v = verify_in_unhurried(&sentinel_dir.pins(), me()).unwrap();
        let Spawned {
            child: mut sentinel,
            stdin,
            ..
        } = spawn(&sentinel_v, vec![], OutputMode::Plain).unwrap();
        drop(stdin);
        let sentinel_pid = sentinel.id().unwrap();
        ready(&sentinel_dir, sentinel_pid).await;

        let fake = FakeDir::new(&["exit=0"]);
        let v = verify_in_unhurried(&fake.pins(), me()).unwrap();
        let Spawned {
            mut child, stdin, ..
        } = spawn(&v, vec![], OutputMode::Plain).unwrap();
        drop(stdin);
        assert_eq!(child.wait().await, ExitKind::Code(0));
        assert_eq!(child.id(), None);
        for stage in [Stage::Hup, Stage::Int, Stage::Term, Stage::Kill] {
            assert_eq!(child.signal(stage), Signalled::NoChild);
        }
        assert_eq!(child.reconnect(), Signalled::NoChild);
        assert_eq!(sentinel_dir.record(sentinel_pid).signals, "");
        // Task 014: SIGHUP and SIGUSR2 reach the live child, one after the other.
        let send: [(&dyn Fn() -> Signalled, &str); 2] = [
            (&|| sentinel.signal(Stage::Hup), "HUP\n"),
            (&|| sentinel.reconnect(), "HUP\nUSR2\n"),
        ];
        for (sent, want) in send {
            assert_eq!(sent(), Signalled::Sent);
            let end = Instant::now() + FAKE_WAIT;
            while sentinel_dir.record(sentinel_pid).signals != want {
                assert!(
                    Instant::now() < end,
                    "the sentinel never saw {want:?}: {:?}",
                    sentinel_dir.record(sentinel_pid).signals
                );
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
        assert_eq!(sentinel.signal(Stage::Int), Signalled::Sent);
        let end = Instant::now() + FAKE_WAIT;
        while !sentinel_dir.record(sentinel_pid).signals.ends_with("INT\n") {
            assert!(
                Instant::now() < end,
                "the sentinel never saw its own signal"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(
            sentinel_dir.record(sentinel_pid).signals,
            "HUP\nUSR2\nINT\n"
        );
        assert_eq!(sentinel.signal(Stage::Kill), Signalled::Sent);
        assert_eq!(sentinel.wait().await, ExitKind::Signal(9));
    }

    /// `write_secret` to a child that exited before reading fails with `BrokenPipe`.
    #[tokio::test]
    async fn write_to_an_exited_child_fails() {
        let fake = FakeDir::new(&["exit-early"]);
        let v = verify_in_unhurried(&fake.pins(), me()).unwrap();
        let Spawned {
            mut child, stdin, ..
        } = spawn(&v, vec![], OutputMode::Plain).unwrap();
        // Reaping is fine here: only the read end matters, and it closed with the child.
        assert_eq!(child.wait().await, ExitKind::Code(7));
        let secret = Secret::Password(ocui_core::ipc::WirePassword::parse("pw".into()).unwrap());
        let err = write_secret(stdin, &secret).await.unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::BrokenPipe);
    }

    /// T35: `write_secret` writes a Session cookie + `\n`, like the password.
    #[tokio::test]
    async fn write_secret_cookie_arm() {
        let fake = FakeDir::new(&[]);
        let v = verify_in_unhurried(&fake.pins(), me()).unwrap();
        let Spawned {
            mut child, stdin, ..
        } = spawn(&v, vec![], OutputMode::Plain).unwrap();
        let cookie =
            ocui_core::credentials::SessionCookie::from_bytes(b"DSID=a; DSFirst=b").unwrap();
        write_secret(stdin, &Secret::Cookie(cookie)).await.unwrap();
        let pid = child.id().unwrap();
        ready(&fake, pid).await;
        assert_eq!(fake.record(pid).stdin, b"DSID=a; DSFirst=b\n");
        assert_eq!(child.signal(Stage::Kill), Signalled::Sent);
        child.wait().await;
    }

    /// Reads one line from `out` within 2 s; `None` when nothing complete arrived.
    async fn line_within_2s(out: &mut tokio::process::ChildStdout) -> Option<Vec<u8>> {
        let mut got = Vec::new();
        let read = async {
            let mut b = [0u8; 64];
            loop {
                let n = out.read(&mut b).await.ok()?;
                if n == 0 {
                    return None;
                }
                got.extend_from_slice(&b[..n]);
                if got.ends_with(b"\n") {
                    return Some(());
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(2), read)
            .await
            .ok()
            .flatten()
            .map(|()| got)
    }

    /// Runs `/usr/bin/sed -e ''` (libc stdio) with `cmd`'s environment, writes `c\n` with stdin
    /// held open, and returns what arrived within 2 s and whether sed was still running then.
    async fn sed_echo(mut cmd: Command) -> (Option<Vec<u8>>, bool) {
        let mut child = cmd
            .args(["-e", ""])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(b"c\n").await.unwrap();
        stdin.flush().await.unwrap();
        let mut out = child.stdout.take().unwrap();
        let got = line_within_2s(&mut out).await;
        let alive = child.try_wait().unwrap().is_none();
        drop(stdin);
        let _ = child.kill().await;
        (got, alive)
    }

    /// T38b (F3/F4): the environment `spawn` uses makes a libc-stdio child's stdout line-buffered
    /// on a pipe; without `STDBUF1` (red control) the same child holds its line back.
    #[tokio::test]
    async fn tunnel_env_line_buffers_libc_stdout() {
        let mut with = Command::new("/usr/bin/sed");
        apply_tunnel_env(&mut with);
        let (got, alive) = sed_echo(with).await;
        assert_eq!(got.as_deref(), Some(&b"c\n"[..]));
        assert!(
            alive,
            "sed must still run: the line came from line buffering, not exit"
        );

        let mut without = Command::new("/usr/bin/sed");
        without.env_clear().env("PATH", TUNNEL_PATH);
        let (got, alive) = sed_echo(without).await;
        assert_eq!(got, None, "fully buffered on a pipe without STDBUF1");
        assert!(alive);
    }
}
