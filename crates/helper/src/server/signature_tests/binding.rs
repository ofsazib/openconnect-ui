//! Task 030 fix round 2: the peer binding. The audit token is read at accept, before the permit
//! wait (T41); the verified token is re-read before each frame read before `Subscribe` is
//! handled and before each subscriber write, and only the same 8 words pass (T42–T47). T48 and T49 pin what passes today (Known
//! limit 10): a `sendfile(2)` writer and a `select` reader are never the socket's last user.
//! Real peers are `/usr/bin/perl` scripts (Apple-signed, `com.apple.perl`) and a compiled C
//! holder (T48); Apple's `/bin/sleep` and `/bin/cat` stand in for the signed Agent, with a
//! test-defined requirement they meet.

use std::io::{BufRead, BufReader, Write};
use std::process::ChildStdin;
use std::sync::mpsc;
use std::time::Instant;

use core_foundation::base::TCFType;
use core_foundation::data::CFData;
use security_framework::os::macos::code_signing::{
    Flags, GuestAttributes, SecCode, SecRequirement,
};

use super::*;
use crate::server::signature::PeerBinding;

/// The requirement `/bin/sleep` meets (the stand-in for the signed Agent).
const SLEEP_REQ: &str = "anchor apple and identifier \"com.apple.sleep\"";

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

fn frames(reqs: &[Request]) -> String {
    let mut out = Vec::new();
    for r in reqs {
        out.extend(encode(r).unwrap());
    }
    hex(&out)
}

fn rejected_frame() -> Vec<u8> {
    encode(&Reply::Error {
        code: IpcError::PeerRejected,
    })
    .unwrap()
}

/// Decodes one hex-encoded frame (header + body) as the perl peers print it.
fn reply_of_hex(text: &str) -> Option<Reply> {
    let bytes: Vec<u8> = (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect::<Option<_>>()?;
    if bytes.len() < 4 {
        return None;
    }
    decode_reply(&bytes[4..]).ok()
}

/// `SecCodeCheckValidity` of the token's code against a test-defined requirement text.
fn check_req(token: &AuditToken, req: &str) -> Result<(), SignatureFailure> {
    let requirement: SecRequirement = req.parse().unwrap();
    let bytes: Vec<u8> = token.words().iter().flat_map(|w| w.to_ne_bytes()).collect();
    let data = CFData::from_buffer(&bytes);
    let mut attrs = GuestAttributes::new();
    attrs.set_audit_token(data.as_concrete_TypeRef());
    let code = SecCode::copy_guest_with_attribues(None, &attrs, Flags::NONE)
        .map_err(|e| SignatureFailure::NoGuest { status: e.code() })?;
    code.check_validity(Flags::NONE, &requirement)
        .map_err(|e| ocui_core::ipc::classify_check_status(e.code()))
}

/// Waits until process `pid` runs `/bin/<name>` (its exec finished).
fn wait_exec(pid: u32, name: &str) {
    let deadline = Instant::now() + WAIT;
    loop {
        let out = Command::new("/bin/ps")
            .args(["-o", "comm=", "-p", &pid.to_string()])
            .output()
            .unwrap();
        if String::from_utf8_lossy(&out.stdout).trim().ends_with(name) {
            return;
        }
        assert!(Instant::now() < deadline, "pid {pid} never exec'd {name}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

// ---------- unit: the binding and the read order ----------

/// T42 (G1 re-check, default branch): `Unchecked` never reads the token; `Verified` passes only
/// the same 8 words; each single-word change is `PeerChanged`; each read error is
/// `TokenUnavailable`.
#[test]
fn recheck_table() {
    assert_eq!(
        PeerBinding::Unchecked.recheck(|| panic!("a dev build never reads the token")),
        Ok(())
    );
    let words = [501, 501, 20, 501, 20, 4242, 100_001, 77];
    let bound = PeerBinding::Verified(AuditToken::from_raw(words));
    assert_eq!(bound.recheck(|| Ok(AuditToken::from_raw(words))), Ok(()));
    for i in 0..8 {
        for changed in [words[i].wrapping_add(1), 0, u32::MAX] {
            let mut other = words;
            other[i] = changed;
            if other == words {
                continue;
            }
            assert_eq!(
                bound.recheck(|| Ok(AuditToken::from_raw(other))),
                Err(SignatureFailure::PeerChanged),
                "word {i} = {changed}"
            );
        }
    }
    for kind in [
        std::io::ErrorKind::NotConnected,
        std::io::ErrorKind::Interrupted,
        std::io::ErrorKind::WouldBlock,
        std::io::ErrorKind::InvalidInput,
        std::io::ErrorKind::Other,
    ] {
        assert_eq!(
            bound.recheck(|| Err(std::io::Error::from(kind))),
            Err(SignatureFailure::TokenUnavailable),
            "{kind:?}"
        );
    }
}

/// T41 (normal F1, order): with all 4 permits held, the token is read (once) although the check
/// then times out waiting for a permit, and the verifier never runs: the token is read before the
/// permit wait.
#[tokio::test]
async fn token_is_read_before_the_permit_wait() {
    let fake = Fake::new(Ok(()));
    let permits = Arc::new(tokio::sync::Semaphore::new(
        ocui_core::ipc::SIGNATURE_CHECK_PERMITS,
    ));
    let held = Arc::clone(&permits)
        .acquire_many_owned(u32::try_from(ocui_core::ipc::SIGNATURE_CHECK_PERMITS).unwrap())
        .await
        .unwrap();
    let check = SignatureCheck::Enforced {
        verifier: fake.clone(),
        timeout: Duration::from_millis(100),
        permits,
    };
    let reads = AtomicUsize::new(0);
    let result = check_signature(&check, || {
        reads.fetch_add(1, Ordering::SeqCst);
        Ok(AuditToken::from_raw([7; 8]))
    })
    .await;
    assert_eq!(result, Err(SignatureFailure::Timeout));
    assert_eq!(
        reads.load(Ordering::SeqCst),
        1,
        "read before the permit wait"
    );
    assert_eq!(fake.gate.calls(), 0);
    drop(held);
}

// ---------- real peers: exec after the token read ----------

/// A perl peer that connects, queues `frames` (hex, `-` for none), waits for a line on stdin, then
/// execs `/bin/<target>` keeping the socket (`cat` reads it as stdin and copies it to stdout).
fn exec_peer(socket: &Path, frames: &str, target: &str) -> Child {
    const SCRIPT: &str = r"use Socket; $^F = 255;
my ($path, $fr, $target) = @ARGV;
socket(S, PF_UNIX, SOCK_STREAM, 0) or die;
connect(S, pack_sockaddr_un($path)) or die;
syswrite(S, pack('H*', $fr)) if $fr ne '-';
my $go = <STDIN>;
if ($target eq 'cat') { open(STDIN, '<&', \*S) or die; exec('/bin/cat') or die; }
exec('/bin/sleep', '10') or die;
";
    Command::new("/usr/bin/perl")
        .args(["-e", SCRIPT])
        .arg(socket)
        .args([frames, target])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

/// Lets the exec peer go, then waits until its exec finished.
fn release_exec(stdin: &mut ChildStdin, pid: u32, target: &str) {
    stdin.write_all(b"go\n").unwrap();
    stdin.flush().unwrap();
    wait_exec(pid, target);
}

/// T43 (control): the peer's token changes on its exec; the exec'd `/bin/sleep` meets
/// [`SLEEP_REQ`] (so the requirement is a real stand-in), and the token read before the exec no
/// longer names any code (`NoGuest`).
#[tokio::test]
async fn exec_changes_the_token_and_the_new_image_meets_the_requirement() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("h.sock");
    let listener = StdListener::bind(&path).unwrap();
    let mut child = exec_peer(&path, "-", "sleep");
    let (stream, _) = listener.accept().unwrap();
    let before = peer_audit_token(&stream).unwrap();
    assert_eq!(
        check_req(&before, SLEEP_REQ),
        Err(SignatureFailure::RequirementNotMet),
        "perl itself does not meet it"
    );
    let mut stdin = child.stdin.take().unwrap();
    release_exec(&mut stdin, child.id(), "sleep");
    // The exec may still be settling when `ps` names the new image: read until the token names
    // code that answers.
    let deadline = Instant::now() + WAIT;
    let (after, verdict) = loop {
        let after = peer_audit_token(&stream).unwrap();
        let verdict = check_req(&after, SLEEP_REQ);
        if verdict.is_ok() || Instant::now() > deadline {
            break (after, verdict);
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    stop(&mut child);
    assert_eq!(verdict, Ok(()));
    assert_ne!(after, before);
    assert_eq!(after.words()[5], before.words()[5], "same pid");
    let stale = check_req(&before, SLEEP_REQ);
    assert!(
        matches!(stale, Err(SignatureFailure::NoGuest { .. })),
        "{stale:?}"
    );
}

/// Verifies against [`SLEEP_REQ`] only after it let the exec peer exec `/bin/sleep`: the token it
/// got was read before that exec.
struct ExecThenCheck {
    peer: Mutex<Option<(ChildStdin, u32)>>,
    results: Mutex<Vec<Result<(), SignatureFailure>>>,
}

impl PeerVerifier for ExecThenCheck {
    fn verify(&self, token: &AuditToken) -> Result<(), SignatureFailure> {
        let (mut stdin, pid) = self.peer.lock().unwrap().take().unwrap();
        release_exec(&mut stdin, pid, "sleep");
        let result = check_req(token, SLEEP_REQ);
        self.results.lock().unwrap().push(result);
        result
    }
}

/// T44 (normal F1 real-peer row): through `connection::handle`, a peer that execs an allowed
/// binary after the Helper read its token is checked with the pre-exec token: `NoGuest`, never
/// `Ok`; its queued frames are never handled.
#[tokio::test]
async fn exec_after_the_token_read_is_no_guest() {
    let logs = capture_logs();
    let verifier = Arc::new(ExecThenCheck {
        peer: Mutex::new(None),
        results: Mutex::new(Vec::new()),
    });
    let rig = rig(enforced(verifier.clone(), WAIT), me());
    let mut child = exec_peer(&rig.path, &frames(&[hello(), Request::Ping {}]), "sleep");
    *verifier.peer.lock().unwrap() = Some((child.stdin.take().unwrap(), child.id()));
    let task = rig.serve_one().await;
    task.await.unwrap();
    stop(&mut child);
    let results = verifier.results.lock().unwrap().clone();
    assert_eq!(results.len(), 1);
    assert!(
        matches!(results[0], Err(SignatureFailure::NoGuest { .. })),
        "{results:?}"
    );
    let text = logs.text();
    assert!(text.contains("kind=\"no_guest\""), "{text}");
    assert!(!text.contains("hello_accepted"), "{text}");
    assert!(!text.contains("event=\"pong\""), "{text}");
}

/// T45 (security F1 exec shape, permanent): a verifier that accepts the pre-exec token (a stand-in
/// for a check that passed) does not let the exec'd image's queued `Hello`+`Ping` through: the
/// re-read token differs (exec) → `PeerRejected`, logged `peer_changed`.
#[tokio::test]
async fn exec_after_a_passed_check_is_peer_rejected() {
    let logs = capture_logs();
    let fake = Fake::gated(Ok(()), |_| true);
    let _open = OpenOnDrop(Arc::clone(&fake.gate));
    let rig = rig(enforced(fake.clone(), WAIT), me());
    let mut child = exec_peer(&rig.path, &frames(&[hello(), Request::Ping {}]), "cat");
    let task = rig.serve_one().await;
    fake.gate.wait_calls(1).await;
    let mut stdin = child.stdin.take().unwrap();
    let pid = child.id();
    tokio::task::spawn_blocking(move || release_exec(&mut stdin, pid, "cat"))
        .await
        .unwrap();
    fake.gate.open();
    task.await.unwrap();
    let out = tokio::task::spawn_blocking(move || child.wait_with_output().unwrap())
        .await
        .unwrap();
    assert_eq!(out.stdout, rejected_frame());
    let text = logs.text();
    assert!(text.contains("kind=\"peer_changed\""), "{text}");
    assert!(!text.contains("hello_accepted"), "{text}");
}

// ---------- real peers: another holder of the socket ----------

/// A perl peer P that connects, sends `p_frames` (hex, `-` for none) and prints each of
/// `p_replies` replies (`P <hex>`), then forks K holding the same socket. K prints `F <pid>`,
/// waits for a line on stdin, sends `k_frames` (`-` for none), prints `R`, then reads: in
/// [`KRead::Recv`] one reply with blocking `sysread`s (`K <hex>` or `K EOF`); in
/// [`KRead::Select`] it waits with `select` until the socket is readable, waits 0.5 s more, then
/// reads everything buffered in one `sysread` (`K <hex>`). P then sleeps.
struct Holder {
    child: Child,
    stdin: ChildStdin,
    lines: mpsc::Receiver<String>,
    k_pid: Option<u32>,
}

impl Holder {
    fn spawn(socket: &Path, p_frames: &str, p_replies: usize, k_frames: &str) -> Self {
        Self::spawn_reading(socket, p_frames, p_replies, k_frames, KRead::Recv)
    }

    fn spawn_reading(
        socket: &Path,
        p_frames: &str,
        p_replies: usize,
        k_frames: &str,
        k_read: KRead,
    ) -> Self {
        const SCRIPT: &str = r"use Socket; use IO::Handle; use IO::Select; STDOUT->autoflush(1); $SIG{PIPE} = 'IGNORE';
my ($path, $pfr, $pn, $kfr, $kread) = @ARGV;
socket(S, PF_UNIX, SOCK_STREAM, 0) or die;
connect(S, pack_sockaddr_un($path)) or die;
sub reply { my ($h, $b, $t) = ('', '', '');
  while (length($h) < 4) { sysread(S, $t, 4 - length($h)) or return 'EOF'; $h .= $t; }
  my $n = unpack('N', $h);
  while (length($b) < $n) { sysread(S, $t, $n - length($b)) or return 'EOF'; $b .= $t; }
  return unpack('H*', $h . $b); }
syswrite(S, pack('H*', $pfr)) if $pfr ne '-';
for (1 .. $pn) { print 'P ', reply(), qq(\n); }
my $k = fork(); die unless defined $k;
if ($k == 0) {
  print qq(F $$\n); my $go = <STDIN>;
  syswrite(S, pack('H*', $kfr)) if $kfr ne '-';
  print qq(R\n);
  if ($kread eq 'select') {
    IO::Select->new(\*S)->can_read(10); select(undef, undef, undef, 0.5);
    my $b = ''; sysread(S, $b, 65536); print 'K ', unpack('H*', $b), qq(\n); exit 0; }
  print 'K ', reply(), qq(\n); exit 0; }
sleep 30;
";
        let child = Command::new("/usr/bin/perl")
            .args(["-e", SCRIPT])
            .arg(socket)
            .args([p_frames, &p_replies.to_string(), k_frames])
            .arg(match k_read {
                KRead::Recv => "recv",
                KRead::Select => "select",
            })
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        Self::attach(child)
    }

    /// Reads `child`'s stdout lines (it must print `F <pid>` for its holder) and keeps its stdin.
    fn attach(mut child: Child) -> Self {
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { return };
                if tx.send(line).is_err() {
                    return;
                }
            }
        });
        Self {
            child,
            stdin,
            lines,
            k_pid: None,
        }
    }

    /// The next stdout line, waiting at most [`WAIT`].
    async fn line(&mut self) -> String {
        let lines = std::mem::replace(&mut self.lines, mpsc::channel().1);
        let (lines, line) = tokio::task::spawn_blocking(move || {
            let line = lines.recv_timeout(WAIT).expect("a line from the peer");
            (lines, line)
        })
        .await
        .unwrap();
        self.lines = lines;
        if let Some(pid) = line.strip_prefix("F ") {
            self.k_pid = Some(pid.parse().unwrap());
        }
        line
    }

    /// The next `<who> <hex>` line, decoded.
    async fn reply(&mut self, who: &str) -> Option<Reply> {
        let line = self.line().await;
        let rest = line
            .strip_prefix(who)
            .and_then(|l| l.strip_prefix(' '))
            .unwrap_or_else(|| panic!("expected {who}, got {line}"));
        reply_of_hex(rest)
    }

    /// Lets K go.
    fn go(&mut self) {
        self.stdin.write_all(b"go\n").unwrap();
        self.stdin.flush().unwrap();
    }

    fn stop(mut self) {
        if let Some(pid) = self.k_pid {
            let _ = nix::sys::signal::kill(
                nix::unistd::Pid::from_raw(i32::try_from(pid).unwrap()),
                nix::sys::signal::Signal::SIGKILL,
            );
        }
        stop(&mut self.child);
    }
}

/// How K uses the socket P (the verified process) connected.
#[derive(Debug, Clone, Copy)]
enum KShape {
    /// Control: K does nothing; P's own `Hello`+`Ping` are served.
    PAlone,
    /// K sends `Hello`+`Ping` as the first frames after the check (P idle).
    FirstFrames,
    /// P said `Hello` and got its reply; K then sends `Ping`.
    MidSession,
    /// P subscribed; K then sends a frame on the subscribed connection.
    SubscribedFrame,
}

/// How K reads.
#[derive(Debug, Clone, Copy)]
enum KRead {
    /// Blocking `sysread`s: the read makes K the socket's last user.
    Recv,
    /// `select` first, then one `sysread`: waiting does not make K the last user.
    Select,
}

/// T46 (security F1 fork-holder, permanent): the verifier accepts P (a stand-in for a passed
/// check). Each frame K sends with `write` on P's socket is refused with `PeerRejected` (logged
/// `peer_changed`) and never handled; P alone is served (control). A frame K sends with
/// `sendfile` is served (T48, Known limit 10).
#[tokio::test]
async fn frames_from_another_holder_are_peer_rejected() {
    for shape in [
        KShape::PAlone,
        KShape::FirstFrames,
        KShape::MidSession,
        KShape::SubscribedFrame,
    ] {
        let logs = capture_logs();
        let fake = Fake::new(Ok(()));
        let rig = rig(enforced(fake.clone(), WAIT), me());
        let both = frames(&[hello(), Request::Ping {}]);
        let (p_frames, p_replies, k_frames) = match shape {
            KShape::PAlone => (both.clone(), 2, "-".to_owned()),
            KShape::FirstFrames => ("-".to_owned(), 0, both.clone()),
            KShape::MidSession => (frames(&[hello()]), 1, frames(&[Request::Ping {}])),
            KShape::SubscribedFrame => (
                frames(&[hello(), Request::Subscribe {}]),
                2,
                frames(&[Request::Ping {}]),
            ),
        };
        let mut peer = Holder::spawn(&rig.path, &p_frames, p_replies, &k_frames);
        let task = rig.serve_one().await;
        fake.gate.wait_calls(1).await;
        let mut p_got = Vec::new();
        for _ in 0..p_replies {
            p_got.push(peer.reply("P").await);
        }
        assert!(peer.line().await.starts_with("F "), "{shape:?}");
        let text = match shape {
            KShape::PAlone => {
                assert!(matches!(p_got[0], Some(Reply::Hello { .. })), "{p_got:?}");
                assert!(matches!(p_got[1], Some(Reply::Pong { .. })), "{p_got:?}");
                peer.stop();
                task.await.unwrap();
                let text = logs.text();
                assert!(!text.contains("peer_changed"), "{text}");
                continue;
            }
            KShape::FirstFrames | KShape::MidSession | KShape::SubscribedFrame => {
                peer.go();
                assert_eq!(peer.line().await, "R", "{shape:?}");
                assert_eq!(
                    peer.reply("K").await,
                    Some(Reply::Error {
                        code: IpcError::PeerRejected
                    }),
                    "{shape:?}"
                );
                task.await.unwrap();
                peer.stop();
                logs.text()
            }
        };
        assert!(text.contains("kind=\"peer_changed\""), "{shape:?}: {text}");
        assert!(!text.contains("event=\"pong\""), "{shape:?}: {text}");
        match shape {
            KShape::MidSession => {
                assert!(matches!(p_got[0], Some(Reply::Hello { .. })), "{p_got:?}");
            }
            KShape::SubscribedFrame => {
                assert!(
                    matches!(p_got[1], Some(Reply::StateChanged { .. })),
                    "{p_got:?}"
                );
            }
            KShape::PAlone | KShape::FirstFrames => {}
        }
    }
}

/// T47 (security F1 fork-holder, subscriber write path): P subscribed; K only reads. The next
/// event is not written to the socket K last used: K gets `PeerRejected` (logged `peer_changed`)
/// instead of the `StateChanged`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn events_are_not_written_once_another_holder_used_the_socket() {
    let fake = Fake::new(Ok(()));
    let rig = rig(enforced(fake.clone(), WAIT), me());
    let mut peer = Holder::spawn(
        &rig.path,
        &frames(&[hello(), Request::Subscribe {}]),
        2,
        "-",
    );
    let task = rig.serve_one().await;
    assert!(matches!(peer.reply("P").await, Some(Reply::Hello { .. })));
    assert!(matches!(
        peer.reply("P").await,
        Some(Reply::StateChanged { .. })
    ));
    assert!(peer.line().await.starts_with("F "));
    peer.go();
    assert_eq!(peer.line().await, "R");
    // K is now blocked reading the socket. Publish an event: a `Connect` from another peer.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let mut other = rig.client().await;
    let other_task = rig.serve_one().await;
    send(&mut other, &hello()).await;
    assert!(matches!(
        read_reply(&mut other).await,
        Some(Reply::Hello { .. })
    ));
    send_body(&mut other, &connect_body()).await;
    assert!(read_reply(&mut other).await.is_some());
    assert_eq!(
        peer.reply("K").await,
        Some(Reply::Error {
            code: IpcError::PeerRejected
        })
    );
    task.await.unwrap();
    peer.stop();
    drop(other);
    other_task.await.unwrap();
}

/// All frames in one hex-encoded read.
fn replies_of_hex(text: &str) -> Vec<Reply> {
    let bytes: Vec<u8> = (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect();
    let mut rest = &bytes[..];
    let mut out = Vec::new();
    while rest.len() >= 4 {
        let len = usize::try_from(u32::from_be_bytes(rest[..4].try_into().unwrap())).unwrap();
        assert!(rest.len() >= 4 + len, "a whole frame");
        out.push(decode_reply(&rest[4..4 + len]).unwrap());
        rest = &rest[4 + len..];
    }
    assert!(rest.is_empty(), "whole frames only");
    out
}

/// A C peer: P connects and forks K, then never uses the socket. K prints `F <pid>`, waits for a
/// line on stdin, writes the file `frames` to the socket with `sendfile(2)`, prints `S <bytes>`
/// and sleeps.
fn sendfile_holder(socket: &Path, frames: &Path, bins: &Path) -> Holder {
    let src = bins.join("sendfile_holder.c");
    std::fs::write(
        &src,
        r#"#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/types.h>
#include <sys/uio.h>
#include <sys/un.h>
#include <unistd.h>
int main(int argc, char **argv) {
    struct sockaddr_un a; memset(&a, 0, sizeof a); a.sun_family = AF_UNIX;
    strncpy(a.sun_path, argv[1], sizeof a.sun_path - 1);
    int s = socket(AF_UNIX, SOCK_STREAM, 0);
    if (connect(s, (struct sockaddr *)&a, sizeof a) != 0) return 3;
    if (fork() != 0) { sleep(30); return 0; }
    printf("F %d\n", getpid()); fflush(stdout);
    char line[16]; if (!fgets(line, sizeof line, stdin)) return 4;
    int f = open(argv[2], O_RDONLY); off_t len = 0;
    if (f < 0 || sendfile(f, s, 0, &len, NULL, 0) != 0) return 5;
    printf("S %lld\n", (long long)len); fflush(stdout);
    sleep(30); return 0;
}
"#,
    )
    .unwrap();
    let bin = bins.join("sendfile_holder");
    let st = Command::new("cc")
        .arg(&src)
        .arg("-o")
        .arg(&bin)
        .status()
        .unwrap();
    assert!(st.success(), "cc failed");
    let child = Command::new(&bin)
        .arg(socket)
        .arg(frames)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    Holder::attach(child)
}

/// T48 (review r2 security F1, Known limit 10 pinned): a holder K that writes with `sendfile(2)`
/// does not become the socket's last user, so its `Hello` + `Ping` pass the re-check and are
/// served (`pong` logged, no `peer_changed`) while P never touches the socket. This pins today's
/// behaviour; follow-up 030.01 must flip it.
#[tokio::test]
async fn known_limit_sendfile_holder_frames_are_served() {
    let logs = capture_logs();
    let fake = Fake::new(Ok(()));
    let rig = rig(enforced(fake.clone(), WAIT), me());
    let bins = tempfile::tempdir().unwrap();
    let frames_file = bins.path().join("frames");
    let mut bytes = encode(&hello()).unwrap();
    bytes.extend(encode(&Request::Ping {}).unwrap());
    std::fs::write(&frames_file, &bytes).unwrap();
    let mut peer = sendfile_holder(&rig.path, &frames_file, bins.path());
    let task = rig.serve_one().await;
    fake.gate.wait_calls(1).await;
    assert!(peer.line().await.starts_with("F "));
    peer.go();
    assert_eq!(peer.line().await, format!("S {}", bytes.len()));
    let deadline = std::time::Instant::now() + WAIT;
    while !logs.text().contains("event=\"pong\"") {
        assert!(std::time::Instant::now() < deadline, "{}", logs.text());
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let text = logs.text();
    assert!(text.contains("hello_accepted"), "{text}");
    assert!(!text.contains("peer_changed"), "{text}");
    peer.stop();
    task.await.unwrap();
}

/// T49 (review r2 normal F1, Known limit 10 pinned): P subscribed; K waits with `select` (which
/// does not make it the socket's last user), then reads: it gets the events written meanwhile,
/// never `PeerRejected`. This pins today's behaviour; follow-up 030.01 must flip it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn known_limit_select_reader_gets_the_events() {
    let fake = Fake::new(Ok(()));
    let rig = rig(enforced(fake.clone(), WAIT), me());
    let mut peer = Holder::spawn_reading(
        &rig.path,
        &frames(&[hello(), Request::Subscribe {}]),
        2,
        "-",
        KRead::Select,
    );
    let task = rig.serve_one().await;
    assert!(matches!(peer.reply("P").await, Some(Reply::Hello { .. })));
    assert!(matches!(
        peer.reply("P").await,
        Some(Reply::StateChanged { .. })
    ));
    assert!(peer.line().await.starts_with("F "));
    peer.go();
    assert_eq!(peer.line().await, "R");
    // Publish an event: a `Connect` from another peer.
    let mut other = rig.client().await;
    let other_task = rig.serve_one().await;
    send(&mut other, &hello()).await;
    assert!(matches!(
        read_reply(&mut other).await,
        Some(Reply::Hello { .. })
    ));
    send_body(&mut other, &connect_body()).await;
    assert!(read_reply(&mut other).await.is_some());
    let line = peer.line().await;
    let got = replies_of_hex(line.strip_prefix("K ").unwrap());
    assert!(!got.is_empty(), "{line}");
    for reply in &got {
        assert!(matches!(reply, Reply::StateChanged { .. }), "{got:?}");
    }
    peer.stop();
    drop(other);
    other_task.await.unwrap();
    task.abort();
}
