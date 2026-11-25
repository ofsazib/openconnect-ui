# 006 — reviewer, round 1, security pass

verdict: FAIL
mode: security
pass_sha: 0d624b954f580e1c549b8bec70e98fff5f8912ec

run: quick · branch `task/006-helper-connect-disconnect-and-status-commands` · base `origin/dev` · code at dc67438

Scope (reviewer-rare _Security pass_): steps 1–2, step 4b probes, checks h, i, k on the IPC decode
(G1), the secret path (G2), the single owner (G3), teardown (G4) and the debug-only pins flag (G5).
4.0–4.2 and checks a–g are the normal review's: not run here (run level quick; full gate not run,
by policy). Live probes ran against the debug `helper` binary (`--socket`, `--test-openconnect-dir`
on a temp pins dir with `fake-openconnect`), raw frames over the Unix socket from a Python harness
in `/tmp/rev006/` (deleted).

## Findings (most severe first)

### F1 — `make security` fails: 4 semgrep Blocking hits in the new test-support files

- Where: `crates/test-support/src/bin/fake-openconnect.rs:27` (`current_exe`), `:70` (`args_os`),
  `:99` (`current_exe`); `crates/test-support/src/fake.rs:54` (`current_exe`). Rules
  `rust.lang.security.current-exe.current-exe`, `rust.lang.security.args-os.args-os`.
- Reproduced: `make security-db && make security` → gitleaks clean, cargo audit / deny ok, osv
  "No issues found", then `security: failed: semgrep`, exit 2. All four hits are in files this
  branch adds; the plan deferred `make security` to the reviewer and the impl log has no run of it.
- Not an exploitable issue: both files are dev-only (the fake and its fixture; never in the
  Helper or the bundle) and no production code in the diff uses `current_exe`/`args_os`. But check
  h requires `make security` to pass, and `make check` (the push gate) will fail on it.
- Fixed looks like: each of the four lines carries a reasoned per-line suppression in the repo's
  existing form (precedent `crates/agent/tests/keychain_main_thread.rs:28-29`: a reason comment then
  `// nosemgrep: <rule id>`; an env var can't replace `current_exe` in the fake because the
  Helper clears openconnect's environment); then `make security` exits 0.
- Class: new code tripping the gate's semgrep pack without a reasoned suppression.

| shape (same rule family, whole tree)                          | result             |
| ------------------------------------------------------------- | ------------------ |
| `current_exe` in `fake-openconnect.rs` (tmp root, line 27)    | hit (Blocking)     |
| `current_exe` in `fake-openconnect.rs` (record exe, line 99)  | hit (Blocking)     |
| `args_os` in `fake-openconnect.rs` (line 70)                  | hit (Blocking)     |
| `current_exe` in `fake.rs::fake_bin` (line 54)                | hit (Blocking)     |
| `env::args` in `agent/tests/keychain_main_thread.rs:30` (dev) | suppressed, no hit |
| `current_exe`/`args_os` in `crates/helper/src` (production)   | none used          |

## Probes (live, debug Helper + fake openconnect)

| #   | probe                                                                                                                                                                                                  | result                                                                                                                             |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------- |
| S1  | valid Connect: fake argv / env / stdin                                                                                                                                                                 | argv = 005's (`--passwd-on-stdin`, `--`, URL, no secret); env = `PATH=/usr/bin:/bin:/usr/sbin:/sbin` only; stdin = password + `\n` |
| S2  | Connect + extra top-level `args`, `binary`; profile extra `script`                                                                                                                                     | Malformed, close, 0 spawns                                                                                                         |
| S3  | protocol `openvpn`; server `-s /tmp/x`, `http://…`, `file:///etc/passwd`; username `--script=x`, `-u`, `a\nb`; auth_group `--script=/x`; fingerprint with ` --script=/x`; id `../../x`; reconnect `-1` | Malformed each, 0 spawns                                                                                                           |
| S4  | password: 2 KiB with `\n`, empty, `\u0000`, `\r`, 1025 B, `\n` escape, lone surrogate `\ud800`                                                                                                         | Malformed each, 0 spawns                                                                                                           |
| S5  | password `a b` (not a C line break), `pA"s\ s ` via escapes                                                                                                                                            | accepted; stdin byte-exact (`b'pA"s\\ s \n'`) — consistent with 004's rule                                                         |
| S6  | secret `{"Cookie":…}`, `{"Password":…,"Cookie":…}`, `"Password"`, `null`, missing; profile missing                                                                                                     | Malformed each, 0 spawns                                                                                                           |
| S7  | duplicate `secret`, duplicate profile key (`username` re-set to `--script=x`), `type` second, `type` twice                                                                                             | Malformed each, 0 spawns                                                                                                           |
| S8  | `Exec` with `cmd`, `connect` (case), unknown type + 30000-deep nested body                                                                                                                             | UnknownCommand, close; Helper alive                                                                                                |
| S9  | `Disconnect` with `path`, `Status` with `pid`, `Disconnect` with `pid:null`, trailing bytes, Connect profile 20000-deep                                                                                | Malformed, close; Helper alive                                                                                                     |
| S10 | Hello 0 / 1 / 3 / u32::MAX; Connect/Disconnect/Status/Ping before Hello; Hello twice                                                                                                                   | UnsupportedVersion ×4; OutOfOrder ×5; all closed; 0 spawns                                                                         |
| S11 | wrong peer (`--allowed-uid 4242`) for Hello / Connect / Status / Disconnect                                                                                                                            | PeerRejected before any read; records dir empty                                                                                    |
| S12 | oversize header (Connect body > 64 KiB)                                                                                                                                                                | FrameTooLarge, 0 spawns                                                                                                            |
| S13 | 10 concurrent Connects, separate connections                                                                                                                                                           | 1 Connecting, 9 AlreadyConnected, 1 verify run                                                                                     |
| S14 | 3 pipelined frames on one connection (Connect, Connect, Status)                                                                                                                                        | Connecting, AlreadyConnected, Running                                                                                              |
| S15 | 2 concurrent Disconnects while Running                                                                                                                                                                 | both `Clean`; Status Idle                                                                                                          |
| S16 | Disconnect from B during A's Starting (version gate held); Status from C meanwhile                                                                                                                     | C sees Starting; A gets Connecting; B gets Clean; then Idle                                                                        |
| S17 | ignore-int-term: Disconnect from A; Status + Connect from B during Stopping                                                                                                                            | B: Running / AlreadyConnected at once (actor not blocked); A: Killed at 15.0 s; signals INT, TERM; `teardown_killed` warn          |
| S18 | Agent connection closed right after sending Connect                                                                                                                                                    | Tunnel Running, child alive, new connection's Status = Running                                                                     |
| S19 | Helper SIGTERM with Tunnel Running                                                                                                                                                                     | exit 0, child gone                                                                                                                 |
| S20 | Helper SIGTERM during Starting, gate opened after                                                                                                                                                      | start finishes, child spawned then SIGINT'd, exit 0, no fake left                                                                  |
| S21 | exit=2 / segv / exit=3                                                                                                                                                                                 | Status Exited{Code 2}/{Signal 11}, read once then Idle; Disconnect in Exited → NotConnected; Connect in Exited → Connecting        |
| S22 | `--log-level trace` over S1–S21: planted password in stderr                                                                                                                                            | absent                                                                                                                             |
| S23 | release build: `target/release/helper --test-openconnect-dir /tmp/x`; `strings` for the flag                                                                                                           | clap "unexpected argument", exit 2; 0 occurrences                                                                                  |

G4 (teardown target) is by construction: `RunningChild::signal` reads only the stored tokio
`Child::id()` (None once `wait` reaped it; only the actor's `wait` reaps), no function takes a pid,
the actor's `child` is cleared in the same select branch that reaped it. Confirmed by reading and by
S15/S17/S19 (signals reach only the own child); the reaped-pid case is T31 (not re-run here).

## Checks

- h: `make security` → FAIL (F1). Everything else in it clean (gitleaks: no leaks; cargo audit /
  deny: ok; osv: no issues). No `unsafe` added. No secret in argv/env/logs/replies (S1, S22).
  New deps: tokio `process` feature; test-support (dev-only) takes `tempfile`, `tokio`: workspace
  deps already pinned. Timing-safe comparison: `WirePassword::eq` is test-only (no decision by it).
- i: claims `app.md:107-111` (Refused keeps the connection; env = PATH only; own process group;
  stdin then closed; teardown to that child only) and `app.md:162` (debug-only flag, compiled out)
  hold under S1, S15–S19, S23. README line holds.
- k: G1–G4 are security guards (secret, root process); G5 too. No bypass found beyond F1's gate failure.

## Notes (non-blocking)

- defer/normal review: the helper unit tests leak fake-openconnect processes. `ps` on this host shows
  12 orphaned `…/.tmpXXXX/pins/openconnect --protocol=gp …` (ppid 1, started 00:08, 00:12, 00:41:
  4 per test run), their temp dirs already gone. At least `tunnel::tests::connect_while_running_is_already_connected`
  and `chatty_child_does_not_block` end with the child Running and never disconnect or shut down
  (`kill_on_drop(false)` is deliberate). Fix: end each test that leaves a child Running with
  `h.tunnel.shutdown().await` or a Disconnect (or a Drop on the test `H`). Not a security issue (no secret in their argv).
- accept: `exit-early` through the live Helper replies `Connecting` (the password lands in the
  pipe buffer before the child exits); the `SpawnFailed` path needs the deterministic hook (T32). Race inherent, not a leak.

## Commands run

| command                                                                                               | exit            |
| ----------------------------------------------------------------------------------------------------- | --------------- |
| `git fetch origin`                                                                                    | 0               |
| `git diff origin/dev...HEAD --stat` / `-- <paths>`                                                    | 0               |
| `make security` (first run: advisory db missing in the worktree)                                      | 2               |
| `make security-db && make security`                                                                   | 2 (semgrep, F1) |
| `make x CMD="cargo build --workspace --bins"`                                                         | 0               |
| `python3 -I /tmp/rev006/p1.py` … `p5.py` (S1–S22)                                                     | 0               |
| `make x CMD="cargo build --release -p helper"`; `target/release/helper --test-openconnect-dir /tmp/x` | 0; 2            |
| `node scripts/claims-scan.mjs`                                                                        | 0               |
| `pgrep -fl "pins/openconnect\|target/debug/helper"`                                                   | 0               |
