//! The openconnect child process: spawn, stdin write, signals and wait (task 006).
//!
//! [`spawn`] runs the program of a [`Verified`] handle (the only way to name it) without a shell:
//! the environment [`apply_tunnel_env`] sets (exactly `PATH=`[`TUNNEL_PATH`], `STDBUF1=L`, which
//! makes libc line-buffer openconnect's stdout so the `--printcookie` line arrives at once (task
//! 008), `LC_ALL=C`, which keeps openconnect's messages in the C locale the parser matches
//! (task 018), `GNUTLS_SYSTEM_PRIORITY_FILE=`[`TUNNEL_PRIORITY`]'s copy path, so gnutls reads
//! its priorities only from the root-owned copy (task 031.02), and the Profile's [`ProfileEnv`]
//! variables, which the vpnc-wrapper reads:
//! `OCUI_ROUTING_MODE`, `OCUI_INCLUDE_<n>`, `OCUI_EXTRA_<n>` (task 025), `OCUI_DNS_MODE`,
//! `OCUI_DNS_<n>`, `OCUI_SEARCH_<n>` (task 026)), working
//! directory `/`, its own process group, stdin/stdout/stderr
//! piped, not killed when the handle drops (so a Helper killed with SIGKILL leaves it running:
//! task 006 Known limit 2). stdout and stderr each go to a drain task that reads to EOF through an
//! [`OutputParser`] of its stream in the run's [`OutputMode`], zeroizes each read chunk after
//! parsing it, and sends the [`Signal`]s it yields,
//! in order, on the channel [`Spawned::signals`] receives; once that receiver is gone it keeps
//! reading and drops them, so the child never blocks on a full pipe. A drain logs only the signal
//! kind and, at EOF, its stream and unrecognized-line count; never line text.
//! The stderr drain also arms a [`PROMPT_STALL`] timer while its parser reports a partial line
//! ending in `:` or `: ` (reset by every read) and sends `Signal::Prompt` when it expires; each
//! read is fed with whether the stdin gate was set (task 018).
//! [`write_secret`] sets the stdin gate, then writes the secret and `\n`; it does not close
//! stdin: the caller drops it at once for a cookie run and keeps it for a password run's one
//! answer, which [`write_answer`] writes (`code\n`) before closing it (task 018).
//! [`RunningChild::signal`] and [`RunningChild::reconnect`] (task 014) reach only this child, and
//! only while it is unreaped: neither takes a pid.

use std::ffi::OsString;
use std::io;
use std::os::unix::process::ExitStatusExt;
use std::pin::Pin;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use nix::sys::signal::{Signal as OsSignal, kill};
use nix::unistd::Pid;
use ocui_core::ipc::{ExitKind, OtpCode, Secret};
use ocui_core::openconnect::{OutputMode, OutputParser, PROMPT_STALL, ProfileEnv, Signal, Stream};
use ocui_core::redact::ExposeSecret;
use ocui_core::redact::Zeroizing;
use ocui_core::tunnel::Stage;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::mpsc;
use tokio::time::Sleep;

use super::openconnect::Verified;

/// openconnect's `PATH` (vpnc-script needs `route` and `ifconfig` from `/sbin` and `/usr/sbin`).
pub const TUNNEL_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

/// `STDBUF1=L` (libc line-buffers openconnect's stdout).
pub const TUNNEL_STDBUF: (&str, &str) = ("STDBUF1", "L");

/// openconnect's locale: `LC_ALL=C`, so its own messages are the C-locale texts the parser and
/// the prompt kinds match (task 018).
pub const TUNNEL_LOCALE: (&str, &str) = ("LC_ALL", "C");

/// openconnect's gnutls system priority file (task 031.02): `GNUTLS_SYSTEM_PRIORITY_FILE` =
/// the copy's `etc/gnutls-config` ([`ocui_core::openconnect::paths::GNUTLS_CONFIG`]), so gnutls
/// reads its priorities from the root-owned copy, not from Homebrew's `etc/gnutls/config`.
pub const TUNNEL_PRIORITY: (&str, &str) = (
    "GNUTLS_SYSTEM_PRIORITY_FILE",
    ocui_core::openconnect::paths::GNUTLS_CONFIG,
);

/// Clears `cmd`'s environment and sets exactly `PATH=`[`TUNNEL_PATH`], [`TUNNEL_STDBUF`],
/// [`TUNNEL_LOCALE`] (`LC_ALL=C`), [`TUNNEL_PRIORITY`] (task 031.02) and the pairs of `env` (the Profile's routing, task 025, and
/// DNS, task 026); the one place openconnect's environment is built.
pub fn apply_tunnel_env<'c>(cmd: &'c mut Command, env: &ProfileEnv) -> &'c mut Command {
    cmd.env_clear()
        .env("PATH", TUNNEL_PATH)
        .env(TUNNEL_STDBUF.0, TUNNEL_STDBUF.1)
        .env(TUNNEL_LOCALE.0, TUNNEL_LOCALE.1)
        .env(TUNNEL_PRIORITY.0, TUNNEL_PRIORITY.1);
    for (name, value) in env.iter() {
        cmd.env(name, value);
    }
    cmd
}

/// openconnect's stdin with the gate the stderr drain reads: [`write_secret`] sets it before the
/// secret's first byte (task 018).
#[derive(Debug)]
pub struct GatedStdin {
    stdin: ChildStdin,
    gate: Arc<AtomicBool>,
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
    pub stdin: GatedStdin,
    /// The signals of its stdout and stderr; ends (`None`) when both drains reached EOF.
    pub signals: mpsc::Receiver<Signal>,
}

/// Spawns `verified`'s openconnect with `argv` and the environment of [`apply_tunnel_env`] with
/// `env`; its output is parsed in `mode`.
///
/// # Errors
///
/// The spawn's I/O error, or `BrokenPipe` when a pipe is missing.
pub fn spawn(
    verified: &Verified,
    argv: Vec<OsString>,
    env: &ProfileEnv,
    mode: OutputMode,
) -> io::Result<Spawned> {
    let mut cmd = Command::new(verified.openconnect());
    let mut child = apply_tunnel_env(cmd.args(argv), env)
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(false)
        .spawn()?;
    let (tx, signals) = mpsc::channel(SIGNAL_QUEUE);
    let gate = Arc::new(AtomicBool::new(false));
    if let Some(out) = child.stdout.take() {
        tokio::spawn(drain(
            out,
            Stream::Stdout,
            mode,
            tx.clone(),
            Arc::clone(&gate),
        ));
    }
    if let Some(err) = child.stderr.take() {
        tokio::spawn(drain(err, Stream::Stderr, mode, tx, Arc::clone(&gate)));
    }
    let stdin = child.stdin.take();
    let running = RunningChild { child };
    match stdin {
        Some(stdin) => Ok(Spawned {
            child: running,
            stdin: GatedStdin { stdin, gate },
            signals,
        }),
        None => Err(io::Error::from(io::ErrorKind::BrokenPipe)),
    }
}

/// Reads `from` to EOF through the parser of `stream` in `mode` and sends each signal on `tx`.
/// The read buffer is zeroized after each chunk is parsed. Each chunk is fed with the value of
/// `gate` at its read; while the parser reports an armed prompt line, a [`PROMPT_STALL`] timer
/// runs (restarted by every read) and, when it expires, the prompt is sent (task 018).
async fn drain(
    mut from: impl AsyncRead + Unpin,
    stream: Stream,
    mode: OutputMode,
    tx: mpsc::Sender<Signal>,
    gate: Arc<AtomicBool>,
) {
    let mut parser = OutputParser::with_mode(stream, mode);
    let mut tx = Some(tx);
    let mut buf = Zeroizing::new([0u8; 8192]);
    let mut stall: Option<Pin<Box<Sleep>>> = None;
    loop {
        tokio::select! {
            read = from.read(&mut buf[..]) => {
                let n = match read {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                let signals = parser.feed_gated(&buf[..n], gate.load(Ordering::SeqCst));
                ocui_core::redact::Zeroize::zeroize(&mut buf[..n]);
                for signal in signals {
                    forward(&mut tx, stream, signal).await;
                }
                stall = parser
                    .prompt_armed()
                    .then(|| Box::pin(tokio::time::sleep(PROMPT_STALL)));
            }
            () = wait_stall(&mut stall) => {
                stall = None;
                if let Some(signal) = parser.take_prompt() {
                    forward(&mut tx, stream, signal).await;
                }
            }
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

async fn wait_stall(stall: &mut Option<Pin<Box<Sleep>>>) {
    match stall {
        Some(sleep) => sleep.as_mut().await,
        None => std::future::pending().await,
    }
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

/// Sets the gate, then writes the secret and `\n` to `stdin`; does not close it.
///
/// # Errors
///
/// The write's I/O error (`BrokenPipe` when the child already closed its stdin or exited).
pub async fn write_secret(stdin: &mut GatedStdin, secret: &Secret) -> io::Result<()> {
    let bytes = match secret {
        Secret::Password(p) => p.expose_secret().as_bytes(),
        Secret::Cookie(c) => c.expose_secret().as_bytes(),
        _ => return Err(io::Error::from(io::ErrorKind::InvalidInput)),
    };
    stdin.gate.store(true, Ordering::SeqCst);
    stdin.stdin.write_all(bytes).await?;
    stdin.stdin.write_all(b"\n").await?;
    stdin.stdin.flush().await
}

/// Writes the one-time code and `\n` to `stdin`, then closes it (drop); `code` is dropped
/// (zeroized) on return (task 018).
///
/// # Errors
///
/// The write's I/O error (`BrokenPipe` when the child already closed its stdin or exited).
pub async fn write_answer(mut stdin: GatedStdin, code: OtpCode) -> io::Result<()> {
    stdin
        .stdin
        .write_all(code.expose_secret().as_bytes())
        .await?;
    stdin.stdin.write_all(b"\n").await?;
    stdin.stdin.flush().await?;
    drop(stdin);
    drop(code);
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
    use ocui_core::profile::{DnsInput, ProfileFields, ProfileInput, RoutingInput};

    /// The env of a Profile with `routing` and `dns`.
    fn env_of(routing: RoutingInput, dns: DnsInput) -> ProfileEnv {
        ProfileEnv::of(
            &ProfileFields::parse(&ProfileInput {
                name: "W".into(),
                server_url: "vpn.example.com".into(),
                username: "u".into(),
                routing,
                dns,
                ..ProfileInput::default()
            })
            .unwrap(),
        )
    }

    /// The priority file pair (task 031.02), written here and not imported from `paths.rs`.
    const PRIORITY: &str = "GNUTLS_SYSTEM_PRIORITY_FILE=/Library/PrivilegedHelperTools/dev.ofsazib.openconnect-ui/openconnect/etc/gnutls-config";

    /// The child's environment lines, sorted, without the coverage runtime's own variables.
    async fn env_lines(mut cmd: Command) -> Vec<String> {
        let out = cmd.output().await.unwrap();
        let mut lines: Vec<String> = String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .filter(|l| {
                !["__LLVM_PROFILE_RT_INIT_ONCE", "LLVM_PROFILE_FILE"]
                    .contains(&l.split('=').next().unwrap_or(""))
            })
            .map(str::to_owned)
            .collect();
        lines.sort();
        lines
    }

    /// T4 (task 031.02, AC2, §8b shape 3, G2): TLS variables set on the command before
    /// `apply_tunnel_env` (gnutls' and OpenSSL-style names, and two names defined here) never
    /// reach the child; its one `GNUTLS_*` variable is the copy's priority file and it has no
    /// `SSL*` variable.
    #[tokio::test]
    async fn tunnel_env_drops_parent_tls_vars() {
        let mut cmd = Command::new("/usr/bin/env");
        for (k, v) in [
            ("GNUTLS_SYSTEM_PRIORITY_FILE", "/tmp/ocui-evil.conf"),
            ("GNUTLS_SYSTEM_PRIORITY_FAIL_ON_INVALID", "1"),
            ("GNUTLS_DEBUG_LEVEL", "9"),
            ("SSL_CERT_FILE", "/tmp/ocui-ca.pem"),
            ("SSL_CERT_DIR", "/tmp"),
            ("SSLKEYLOGFILE", "/tmp/ocui-keys"),
            ("GNUTLS_OCUI_T4", "1"),
            ("SSL_OCUI_T4", "1"),
        ] {
            cmd.env(k, v);
        }
        apply_tunnel_env(&mut cmd, &no_routing());
        let lines = env_lines(cmd).await;
        assert_eq!(
            lines,
            [
                PRIORITY,
                "LC_ALL=C",
                "OCUI_DNS_MODE=server",
                "OCUI_ROUTING_MODE=server",
                "PATH=/usr/bin:/bin:/usr/sbin:/sbin",
                "STDBUF1=L"
            ]
        );
        assert_eq!(lines.iter().filter(|l| l.starts_with("GNUTLS_")).count(), 1);
        assert!(lines.iter().all(|l| !l.starts_with("SSL")));
        assert_eq!(
            TUNNEL_PRIORITY.1,
            ocui_core::openconnect::paths::GNUTLS_CONFIG
        );
    }

    fn no_routing() -> ProfileEnv {
        env_of(RoutingInput::default(), DnsInput::default())
    }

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
        } = spawn(&sentinel_v, vec![], &no_routing(), OutputMode::Plain).unwrap();
        drop(stdin);
        let sentinel_pid = sentinel.id().unwrap();
        ready(&sentinel_dir, sentinel_pid).await;

        let fake = FakeDir::new(&["exit=0"]);
        let v = verify_in_unhurried(&fake.pins(), me()).unwrap();
        let Spawned {
            mut child, stdin, ..
        } = spawn(&v, vec![], &no_routing(), OutputMode::Plain).unwrap();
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
            mut child,
            mut stdin,
            ..
        } = spawn(&v, vec![], &no_routing(), OutputMode::Plain).unwrap();
        // Reaping is fine here: only the read end matters, and it closed with the child.
        assert_eq!(child.wait().await, ExitKind::Code(7));
        let secret = Secret::Password(ocui_core::ipc::WirePassword::parse("pw".into()).unwrap());
        let err = write_secret(&mut stdin, &secret).await.unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::BrokenPipe);
    }

    /// T35: `write_secret` writes a Session cookie + `\n`, like the password.
    #[tokio::test]
    async fn write_secret_cookie_arm() {
        let fake = FakeDir::new(&[]);
        let v = verify_in_unhurried(&fake.pins(), me()).unwrap();
        let Spawned {
            mut child,
            mut stdin,
            ..
        } = spawn(&v, vec![], &no_routing(), OutputMode::Plain).unwrap();
        let cookie =
            ocui_core::credentials::SessionCookie::from_bytes(b"DSID=a; DSFirst=b").unwrap();
        write_secret(&mut stdin, &Secret::Cookie(cookie))
            .await
            .unwrap();
        drop(stdin);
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
        apply_tunnel_env(&mut with, &no_routing());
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

    async fn sleep_ms(ms: u64) {
        tokio::time::sleep(Duration::from_millis(ms)).await;
    }

    fn prompt_label(s: Signal) -> (String, bool) {
        match s {
            Signal::Prompt(p) => (
                p.label.as_ref().unwrap().as_str().to_owned(),
                p.before_secret,
            ),
            other => panic!("not a prompt: {other:?}"),
        }
    }

    fn start_drain(
        gate: bool,
    ) -> (
        tokio::io::DuplexStream,
        mpsc::Receiver<Signal>,
        Arc<AtomicBool>,
    ) {
        let (w, r) = tokio::io::duplex(64 * 1024);
        let (tx, rx) = mpsc::channel(16);
        let gate = Arc::new(AtomicBool::new(gate));
        tokio::spawn(drain(
            r,
            Stream::Stderr,
            OutputMode::PrintCookie,
            tx,
            Arc::clone(&gate),
        ));
        (w, rx, gate)
    }

    /// T14 (task 018): the stall timer on paused time: 499 ms → nothing, 500 ms → one prompt;
    /// every read restarts it; a banner with a newline never arms; two reads make one line; no
    /// second prompt for the same line.
    #[tokio::test(start_paused = true)]
    async fn drain_stall_timer() {
        let (mut w, mut rx, _gate) = start_drain(true);
        w.write_all(b"Code: ").await.unwrap();
        sleep_ms(499).await;
        assert!(rx.try_recv().is_err(), "a prompt before 500 ms");
        sleep_ms(2).await;
        assert_eq!(prompt_label(rx.try_recv().unwrap()).0, "Code: ");
        sleep_ms(10_000).await;
        assert!(rx.try_recv().is_err(), "a second prompt for one line");

        // A read restarts the timer.
        let (mut w, mut rx, _gate) = start_drain(true);
        w.write_all(b"Code:").await.unwrap();
        sleep_ms(400).await;
        w.write_all(b" ").await.unwrap();
        sleep_ms(499).await;
        assert!(rx.try_recv().is_err(), "the timer was not restarted");
        sleep_ms(2).await;
        assert_eq!(prompt_label(rx.try_recv().unwrap()).0, "Code: ");

        // A banner line with its newline never arms.
        let (mut w, mut rx, _gate) = start_drain(true);
        w.write_all(b"Please enter your credentials:\n")
            .await
            .unwrap();
        sleep_ms(10_000).await;
        assert!(rx.try_recv().is_err());

        // Two reads, one line.
        let (mut w, mut rx, _gate) = start_drain(true);
        w.write_all(b"Verification ").await.unwrap();
        sleep_ms(100).await;
        w.write_all(b"code: ").await.unwrap();
        sleep_ms(501).await;
        assert_eq!(
            prompt_label(rx.try_recv().unwrap()).0,
            "Verification code: "
        );
        assert!(rx.try_recv().is_err());
    }

    /// T13b / T49f2 (task 018, KL13): bytes written before the gate was set but read after it
    /// count as after; bytes read before it count as before.
    #[tokio::test(start_paused = true)]
    async fn drain_reads_gate_at_read_time() {
        let (w, r) = tokio::io::duplex(1024);
        let mut w = w;
        w.write_all(b"Verification code: ").await.unwrap();
        let gate = Arc::new(AtomicBool::new(true));
        let (tx, mut rx) = mpsc::channel(16);
        tokio::spawn(drain(r, Stream::Stderr, OutputMode::PrintCookie, tx, gate));
        sleep_ms(501).await;
        assert_eq!(
            prompt_label(rx.try_recv().unwrap()),
            ("Verification code: ".to_owned(), false)
        );

        let (mut w, mut rx, gate) = start_drain(false);
        w.write_all(b"Username: ").await.unwrap();
        sleep_ms(10).await;
        gate.store(true, Ordering::SeqCst);
        sleep_ms(491).await;
        assert_eq!(
            prompt_label(rx.try_recv().unwrap()),
            ("Username: ".to_owned(), true)
        );
    }

    /// T93 (task 018, G1b): a locale set on the command before `apply_tunnel_env` does not reach
    /// the child; it gets exactly `LC_ALL=C`, `PATH`, `STDBUF1=L` and (task 031.02) the copy's
    /// `GNUTLS_SYSTEM_PRIORITY_FILE`.
    #[tokio::test]
    async fn tunnel_env_pins_c_locale_over_the_parent() {
        let mut cmd = Command::new("/usr/bin/env");
        cmd.env("LANG", "de_DE.UTF-8").env("LC_ALL", "de_DE.UTF-8");
        apply_tunnel_env(&mut cmd, &no_routing());
        let out = cmd.output().await.unwrap();
        let mut lines: Vec<String> = String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .filter(|l| {
                !["__LLVM_PROFILE_RT_INIT_ONCE", "LLVM_PROFILE_FILE"]
                    .contains(&l.split('=').next().unwrap_or(""))
            })
            .map(str::to_owned)
            .collect();
        lines.sort();
        assert_eq!(
            lines,
            [
                PRIORITY,
                "LC_ALL=C",
                "OCUI_DNS_MODE=server",
                "OCUI_ROUTING_MODE=server",
                "PATH=/usr/bin:/bin:/usr/sbin:/sbin",
                "STDBUF1=L"
            ]
        );
    }

    fn routing(mode: &str, include: &[&str], extra: &[&str]) -> RoutingInput {
        RoutingInput {
            mode: Some(mode.into()),
            include: include.iter().map(|s| (*s).to_owned()).collect(),
            extra: extra.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    fn dns(mode: &str, servers: &[&str], domains: &[&str]) -> DnsInput {
        DnsInput {
            mode: Some(mode.into()),
            servers: servers.iter().map(|s| (*s).to_owned()).collect(),
            search_domains: domains.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    /// T15 (task 026, AC2, §13 each (routing, dns) combination, G3; task 025's T16): the
    /// child's environment is exactly the four fixed variables plus the Profile's routing and
    /// DNS `OCUI_*`, for each of the 3 × 3 cases; variables set on the command before
    /// `apply_tunnel_env` (an `OCUI_SCRIPT`, an `OCUI_DNS_0`, an `INTERNAL_IP4_DNS`, a `PATH`)
    /// never reach it.
    #[tokio::test]
    async fn tunnel_env_is_fixed_plus_profile() {
        let fixed = [
            PRIORITY,
            "LC_ALL=C",
            "PATH=/usr/bin:/bin:/usr/sbin:/sbin",
            "STDBUF1=L",
        ];
        let routings: [(RoutingInput, &[&str]); 3] = [
            (RoutingInput::default(), &["OCUI_ROUTING_MODE=server"]),
            (
                routing("server", &[], &["172.16.0.0/12"]),
                &["OCUI_EXTRA_0=172.16.0.0/12", "OCUI_ROUTING_MODE=server"],
            ),
            (
                routing(
                    "only",
                    &["10.0.0.0/8", "2001:db8::/32"],
                    &["192.168.1.0/24"],
                ),
                &[
                    "OCUI_EXTRA_0=192.168.1.0/24",
                    "OCUI_INCLUDE_0=10.0.0.0/8",
                    "OCUI_INCLUDE_1=2001:0db8:0000:0000:0000:0000:0000:0000/32",
                    "OCUI_ROUTING_MODE=only",
                ],
            ),
        ];
        let dnses: [(DnsInput, &[&str]); 3] = [
            (DnsInput::default(), &["OCUI_DNS_MODE=server"]),
            (
                dns("custom", &["9.9.9.9"], &[]),
                &["OCUI_DNS_0=9.9.9.9", "OCUI_DNS_MODE=custom"],
            ),
            (
                dns(
                    "custom",
                    &["9.9.9.9", "2620:fe::fe"],
                    &["corp.example", "eng.corp.example"],
                ),
                &[
                    "OCUI_DNS_0=9.9.9.9",
                    "OCUI_DNS_1=2620:00fe:0000:0000:0000:0000:0000:00fe",
                    "OCUI_DNS_MODE=custom",
                    "OCUI_SEARCH_0=corp.example",
                    "OCUI_SEARCH_1=eng.corp.example",
                ],
            ),
        ];
        for (r, r_vars) in &routings {
            for (d, d_vars) in &dnses {
                let mut cmd = Command::new("/usr/bin/env");
                cmd.env("OCUI_SCRIPT", "/tmp/evil.sh")
                    .env("OCUI_INCLUDE_5", "0.0.0.0/0")
                    .env("OCUI_DNS_0", "127.0.0.1")
                    .env("OCUI_SEARCH_9", "evil.example")
                    .env("INTERNAL_IP4_DNS", "127.0.0.1")
                    .env("PATH", "/tmp/evilbin")
                    .env("LANG", "de_DE.UTF-8");
                apply_tunnel_env(&mut cmd, &env_of(r.clone(), d.clone()));
                let out = cmd.output().await.unwrap();
                let mut lines: Vec<String> = String::from_utf8(out.stdout)
                    .unwrap()
                    .lines()
                    .filter(|l| {
                        !["__LLVM_PROFILE_RT_INIT_ONCE", "LLVM_PROFILE_FILE"]
                            .contains(&l.split('=').next().unwrap_or(""))
                    })
                    .map(str::to_owned)
                    .collect();
                lines.sort();
                let mut want: Vec<String> = fixed
                    .iter()
                    .chain(r_vars.iter())
                    .chain(d_vars.iter())
                    .map(|s| (*s).to_owned())
                    .collect();
                want.sort();
                assert_eq!(lines, want, "{r:?} {d:?}");
            }
        }
    }
}
