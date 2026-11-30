verdict: FAIL
mode: security
pass_sha: 54dafd6ac572629cb115b3c15edf878ac8fdc5b9

# 030 — security review, round 2

run: quick · scope: the security surface of the fix (603a410): `PeerBinding` and its re-check in `connection.rs` / `signature.rs`, `SignatureFailure::PeerChanged`, Known limits 3 and 10, README and `app.md` claims. Full gate not run, by policy; 4.0–4.2 and checks a–g belong to the normal review (security mode; run level quick: no test-related).

## Guard tests run (evidence for the guard)

- `cargo nextest run -p helper --lib -E 'test(/signature_tests/)'` → 27/27 pass (T41–T47 included).
- `make security` → 0 (all scanners passed).

## Findings

### F1 (blocking, security guard bypass; same class as r1 sec F1): a holder that writes with `sendfile(2)` is never the socket's last user, so its frames pass the re-check — a bypass outside Known limit 10

- Where: `crates/helper/src/server/connection.rs:62` and `:268` (the re-check reads `LOCAL_PEERTOKEN`, which the kernel only updates on `sosend`/`soreceive` paths). Claims it breaks: `README.md:146-149` ("another process that uses the same socket (a forked holder) … gets `PeerRejected`"), task doc §8 Known limit 10 (b) and its last sentence ("(b) and (c) need the checked process … to use the socket in step with the holder", `…release-builds.md:131-140`), plan G1 threat line ("another process holding the same socket that writes a frame … (it is the socket's last user at the next token read)", `030-log-plan.md:87`), T46 docstring ("Every frame K sends on P's socket is refused").
- What: XNU's `sendfile` delivers bytes to a `AF_UNIX` stream socket without updating the socket's `last_pid`. A holder K that shares the socket with the checked process P writes frames with `sendfile`; the re-read token is still P's, `recheck` returns `Ok`, and the frame is served. P does nothing: no "in step" use is needed. K can send any command at any time after the check (not only frames queued before an exec, as (a) says), as long as it does not read (its `recv` makes it the last user).
- Reproduced, real Helper (`listener::bind` + `server::run` + real `connection::handle` / `peer_audit_token`), verifier accepting the first token (stand-in for a passed check, as T45/T46 do); C peer: P connects, forks K, P never touches the socket again; K waits 0.5 s, then writes `Hello` + X:

  | K's write  | Hello+Ping        | Hello+Status             | Hello+Disconnect                                             | Hello+Subscribe                |
  | ---------- | ----------------- | ------------------------ | ------------------------------------------------------------ | ------------------------------ |
  | `write`    | `PeerRejected`    | `PeerRejected`           | `PeerRejected`                                               | `PeerRejected`                 |
  | `sendfile` | `Hello`, **Pong** | `Hello`, **Status** Idle | `Hello`, **Refused NotConnected** (reached the Tunnel actor) | `Hello`, **StateChanged** Idle |

- Reachability: K needs a socket whose accept-time check passed, i.e. Known limit 10 (a) or 3 (exec/pid-reuse before the accept-time read; re-probed: 15/40 under load, below). Once that window is won, the holder drives the session indefinitely; Known limit 10 says only the queued frames are served and that a holder's later frames need the checked process's cooperation. If P dies, the re-read fails (`EINVAL` → `TokenUnavailable`, probed), so this needs P alive.
- Fixed looks like: a human decision (this is not closable by the re-check alone): either Known limit 10 gains this shape explicitly (a holder writing with `sendfile` is never the last user, so its frames pass the re-read without the checked process doing anything), the README / `app.md` / G1 threat line / T46 doc are made true, and 030.01's scope names it (a nonce the holder must read makes it the last user — 030.01's plan then needs a `sendfile` holder row), plus a permanent test pinning today's behaviour; or a design that does not rely on `last_pid` per frame.
- Class: peer identity read from the socket's last user (`last_pid`), not bound to the sender of each frame; a kernel write path that does not set `last_pid` (same class as r1 sec F1).

| shape (K = holder, P = checked process, then a server `LOCAL_PEERTOKEN` read) | result                                                  |
| ----------------------------------------------------------------------------- | ------------------------------------------------------- |
| K `write`                                                                     | token → K (refused)                                     |
| K `writev`                                                                    | token → K                                               |
| K `sendmsg`                                                                   | token → K                                               |
| K `recv` / `recv(MSG_PEEK)`                                                   | token → K                                               |
| K `sendfile` (file → socket)                                                  | **token stays P, bytes delivered → BYPASS** (e2e above) |
| K `aio_write` / `aio_read` on the socket                                      | `ESPIPE` (not supported), token stays P, no data        |
| K `setsockopt(SO_DELEGATED = P's pid)` + write                                | `EACCES`; token → K                                     |
| K `setsockopt(SO_DELEGATED_UUID = P's uuid)` + write                          | accepted, token → K (refused)                           |
| K `ioctl(FIONREAD)` / `getsockopt`                                            | token stays P, no data moves (not a channel)            |
| P exits, K `sendfile`                                                         | token read `EINVAL` → `TokenUnavailable` (fails closed) |

needs permanent test — condensed probe (C peer + helper integration test, removed after the run):

```c
// kprobe <sock> <frames_file> <sendfile|write> <delay_ms>
int s = socket(AF_UNIX, SOCK_STREAM, 0); connect(s, &addr, sizeof addr);
if (fork() != 0) { sleep(2); return 0; }                 // P: never uses the socket again
usleep(delay_ms * 1000); int f = open(frames_file, O_RDONLY); off_t len = 0;
sendfile(f, s, 0, &len, NULL, 0);                         // K: frames reach the Helper, last_pid stays P
usleep(300000); /* recv replies for 1 s, print raw */
```

```rust
// verifier: PeerVerifier that returns Ok for the first token (stand-in for a passed check)
let bound = helper::server::listener::bind(&sp, me, me, helper::helper_version().unwrap(),
    Duration::from_secs(2), SignatureCheck::enforced(Arc::new(AcceptAll(..)), Duration::from_secs(2))).unwrap();
std::thread::spawn(move || { let _ = helper::server::run(bound); });
std::fs::write(&f, [encode(&Hello{..}), encode(&Ping{})].concat());
let out = Command::new(kprobe).args([sock, f, "sendfile", "500"]).output();
// today: stdout contains "Pong"; with `write` instead: exactly Error{PeerRejected}
```

## Re-probes of r1 sec F1 shapes against 603a410

| r1 shape                                                                                         | now                                                                                                                                                                                  |
| ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| exec-after-connect, queued Hello+Ping, perl → `/bin/cat`, real Helper, 24 CPU hogs               | Pong 15/40 (check Ok 15): Known limit 10 (a), as stated                                                                                                                              |
| fork-holder: K writes (`write`) after a passed check, P idle                                     | `PeerRejected` (4/4 commands); T46 covers it                                                                                                                                         |
| fork-holder: K writes with `sendfile` after a passed check, P idle                               | **served** (4/4 commands) → F1                                                                                                                                                       |
| fork-holder with P exec'ing `/bin/sleep` right after connect, K `write` / `sendfile`, under load | accept-time check never passed 0/40 each (race lost) → `PeerRejected` 40/40                                                                                                          |
| re-check skipped on any frame/event path (read of `connection.rs`)                               | none: main loop :62 (incl. bad header / decode error), subscriber frame :268, first event :200, State :210, Otp :217, Lagged :231, Cookie :246; Closed and tunnel-gone write nothing |
| re-check failure                                                                                 | every call site returns after `reject_signature` (fail closed); T42 table; dead P → `EINVAL` → `TokenUnavailable` (probed)                                                           |

## Notes (non-blocking)

- accept: replies to the checked frame (`connection.rs:95`, the `TooManySubscribers` reply at :80) are written without a further re-read; that is Known limit 10 (c) as stated.
- accept: `app.md:105` names only shape (a) in its parenthesis; the finding F1 fix will need this line widened anyway (point it at Known limit 10 as a whole).

## Commands run

| command                                                                                                   | exit      |
| --------------------------------------------------------------------------------------------------------- | --------- |
| `git fetch origin`; `git diff origin/dev...HEAD`; `git show 603a410`                                      | 0         |
| `cc tok.c && ./tok` (temp, /tmp: per-syscall `LOCAL_PEERTOKEN` table)                                     | 0         |
| `cc dead.c && ./dead` (temp: P dead, K `sendfile`)                                                        | 0         |
| `make x CMD="cargo test -p helper --test zz_rev2s_030 -- --nocapture --test-threads=1"` (temp probe, e2e) | 0         |
| `make x CMD="cargo test -p helper --test zz_rev2s_030 race_ -- --nocapture --test-threads=1"` (24 hogs)   | 0         |
| `make x CMD="cargo test -p helper --test zz_rev2s_030 race_fork_holder -- --nocapture --test-threads=1"`  | 0         |
| `make x CMD="cargo nextest run -p helper --lib -E 'test(/signature_tests/)'"`                             | 0 (27/27) |
| `make security`                                                                                           | 0         |
| `node scripts/claims-scan.mjs`                                                                            | 0         |
| temp probes `crates/helper/tests/zz_rev2s_030.rs`, `/tmp/rev2s_030/` removed                              | 0         |
