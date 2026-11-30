verdict: FAIL
mode: security
pass_sha: 98b159dac2f715b848e8d3f87f9da4b8989d6af6

# 030 — security review, round 1

run: quick · scope: the security surface of the diff (G1 peer signature check, G2 build policy, G3 clippy pid/path ban, G4 check-release items 13–14, `.gitleaks.toml` allowlist, `nosemgrep` on `run_child`). Full gate not run, by policy; 4.1–4.2 and checks a–g are the normal review's (security mode).

## 4.0 reuse check (app)

reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:

## Guard tests run (evidence for the guard, not a 4.1 rerun)

- `cargo nextest run -p helper --lib -E 'test(/signature_tests|codesign|cli::tests/)'` → 30/30 pass.
- `cargo nextest run -p helper --test signature --test manifest` → 6/6 pass.

## Findings

### F1 (blocking, security guard bypass): the signature check authenticates whatever image holds the peer's pid when `LOCAL_PEERTOKEN` is read, not the process that wrote the bytes — exec-after-connect passes it

- Where: `crates/helper/src/server/connection.rs:38` (one check, before the frame loop; the queued bytes are read afterwards), `crates/helper/src/platform/codesign.rs:25-28` (`peer_audit_token`), claim in task doc §8 Known limit 3 and plan G1 invariant ("no byte is read from a peer whose audit-token SecCode is not valid"; "pid reuse is closed by the audit token (pid version) by construction").
- What: XNU answers `LOCAL_PEERTOKEN` from the peer socket's `last_pid`, looked up live. A process that connects, queues frames and keeps the fd across `exec` of an allowed binary gets a new pidversion, and the token the Helper reads after the exec is the allowed image's. Probe: perl (`com.apple.perl`) connects, writes `QUEUED-BY-PERL`, execs `/bin/sleep`. Token read at accept: `...,100023,26857586` → check `Err(-67050)`; read 1 s later: `...,100023,26857656` (pidversion changed) → check `Ok(())`; the server then reads `QUEUED-BY-PERL`. The pre-exec token is stale afterwards (`-67065`), so the bypass only needs the exec to finish before the Helper reads the token.
- End to end against the real Helper (`server::listener::bind` + `server::run` + the real `connection::handle`/`peer_audit_token`; a test `PeerVerifier` with requirement `anchor apple and identifier "com.apple.cat"` standing in for the team requirement, `com.apple.cat` standing in for the signed Agent): perl queues Hello+Ping and execs `/bin/cat` with the socket as stdin. With 36 CPU-bound processes, the Helper answered **Pong in 4/60 attempts**. Each failed attempt costs only a `peer_rejected` log line, so retrying until it works is free.
- Interactive variant (fork holder): perl creates the socket, forks K (K holds the same socket), the parent connects and execs the allowed binary; K sends Hello+Ping **after** the check and reads the reply: **Pong 1/80** under the same load. The check runs once per connection, so after one win the unallowed process K drives the whole session with any command in the set (Connect with its own Profile/secret, Disconnect, Kick, Suspend). That goes beyond Known limit 7 ("through their own commands").
- Race window: a 500 µs delay between accept and the token read is enough for 30/30 wins (the same at 2, 5 and 20 ms). With no delay: 0/40 unloaded, 12/100 under load.
- Fixed looks like: the identity the Helper verifies is bound to the bytes it serves. Neither an exec-after-connect peer with queued frames nor a fork-holder that writes after the check is ever served. One possible shape: no byte the peer sent before the check is read (for example, the Helper speaks first with a fresh nonce after the check passes and refuses a connection with bytes already queued), plus the token re-read after every frame and compared with the verified one. That changes the protocol and needs a plan/ADR, so route it to re-plan. Known limit 3 and the README/app.md "serves only peers signed by that team" claims must match what is built. The permanent tests are the two e2e shapes above, using Apple binaries as stand-ins and an injected `PeerVerifier`.
- Class: peer identity read from live process state (pid → current image), not bound to the connecting image or the sender of each frame (TOCTOU between the check and the bytes).

| shape                                                                                                       | result                                                                                        |
| ----------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- |
| connect + queue frames + exec allowed binary (fd inherited), real Helper                                    | BYPASS 4/60 under load (Pong)                                                                 |
| fork-holder: socket shared with child K, parent connects and execs allowed binary, K writes after the check | BYPASS 1/80 under load (Pong to K)                                                            |
| same exec shape, token read 0.5 / 2 / 5 / 20 ms after accept                                                | BYPASS 30/30 each                                                                             |
| same exec shape, immediate token read, idle host                                                            | refused 0/40 wins (race lost, not closed)                                                     |
| pre-exec token kept and re-used after the exec                                                              | refused (`-67065`, stale pidversion)                                                          |
| pid reuse after the connecting process exits (fd held by a child)                                           | not run: needs a pid wrap within the accept→check window; same root cause (`last_pid` lookup) |
| peer exits before the check                                                                                 | refused (T19/T8; impl log real-verifier note)                                                 |

needs permanent test — the probe, condensed (full file kept at `/tmp/zz_probe_030_task030.rs`, outside the repo):

```rust
// helper integration test; ReqVerifier: PeerVerifier running SecCodeCheckValidity(token, REQ)
let bound = helper::server::listener::bind(&sp, me, me, helper::helper_version().unwrap(),
    Duration::from_secs(2), SignatureCheck::enforced(Arc::new(ReqVerifier(
    "anchor apple and identifier \"com.apple.cat\"")), Duration::from_secs(2))).unwrap();
std::thread::spawn(move || { let _ = helper::server::run(bound); });
let hex = hex(encode(&Request::Hello{protocol_version: PROTOCOL_VERSION}) ++ encode(&Request::Ping{}));
let script = format!("use Socket; $^F=255; socket(S,PF_UNIX,SOCK_STREAM,0); \
  connect(S, pack_sockaddr_un('{sock}')); syswrite(S, pack('H*','{hex}')); \
  open(STDIN,'<&',\\*S); exec('/bin/cat');");
// loop under CPU load: perl -e script, stdout piped; assert no run's stdout contains "Pong"
```

## Probes (security surface; new or differing from the impl log)

| probe                                                                                                                                                        | result                                                                                                                                                                                                                                                     |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `LOCAL_PEERTOKEN` before vs after the peer's exec                                                                                                            | token changes (pidversion 26857586 → 26857656); post-exec image verifies → F1                                                                                                                                                                              |
| exec race, e2e real Helper, under load                                                                                                                       | Pong 4/60 → F1                                                                                                                                                                                                                                             |
| fork-holder, e2e real Helper, under load                                                                                                                     | Pong 1/80 → F1                                                                                                                                                                                                                                             |
| `.gitleaks.toml` allowlist: `PLANTED-pw-030` / `PLANTED-pw-031` / `Xq7PLANTED-pw-030Zr9` in a temp repo, gitleaks 8.30.1                                     | allowed / found / found: the regex matches the exact secret only                                                                                                                                                                                           |
| `helper_team_line` with 13 shapes (lower case, trailing space, `))`, embedded newline, `None`, empty, non-ASCII, `*`, two groups, `0.1.0x`, glob in version) | only the exact `ABCDE12345` and `none` lines pass                                                                                                                                                                                                          |
| security-framework 3.7 `code_signing` pub fns vs `clippy.toml`                                                                                               | the only pid/path entries are `set_pid`, `set_other`, `SecCode::path`, `SecStaticCode::from_path`; `SecStaticCode::path`/`check_validity` are reachable only through banned `from_path`; nix has `LocalPeerPid` (banned type) and `LocalPeerCred` (no pid) |
| `nosemgrep` on `run_child` (`signature_tests.rs:720`)                                                                                                        | `#[cfg(test)]` module only, rule-scoped, re-runs the test binary; matches the repo pattern                                                                                                                                                                 |
| guard tests (signature_tests, codesign, cli, tests/signature, tests/manifest)                                                                                | 36/36 pass                                                                                                                                                                                                                                                 |

## Notes (non-blocking)

- accept: `.gitleaks.toml` `regexes` is global, not tied to the fixture's path; the value is an anchored fixture literal (probe above), so the global scope adds nothing real.
- accept: `crates/helper/tests/zz_rev030_exec.rs` is untracked in the worktree and was not written by this review (probably the parallel normal review's probe); left untouched.

## Commands run

| command                                                                                              | exit                               |
| ---------------------------------------------------------------------------------------------------- | ---------------------------------- |
| `git fetch origin`; `git log/diff origin/dev...HEAD`                                                 | 0                                  |
| `node scripts/test-evidence.mjs check --app app --task-doc …030-….md`                                | 1 (reuse: no)                      |
| `make x CMD="cargo test -p helper --test zz_probe_030 -- --nocapture --test-threads=1"` (temp probe) | 0 (token/exec probe)               |
| `make x CMD="cargo test -p helper --test zz_probe_030 exec_race_window_and_load -- --nocapture"`     | 0                                  |
| `make x CMD="cargo test -p helper --test zz_probe_030 e2e_exec_race_real_helper -- --nocapture"`     | 0 (Pong 4/60)                      |
| `make x CMD="cargo test -p helper --test zz_probe_030 e2e_fork_holder_real_helper -- --nocapture"`   | 0 (Pong 1/80)                      |
| `make x CMD="cargo nextest run -p helper --lib -E 'test(/signature_tests\|codesign\|cli::tests/)'"`  | 0 (30/30)                          |
| `make x CMD="cargo nextest run -p helper --test signature --test manifest"`                          | 0 (6/6)                            |
| `gitleaks dir -c .gitleaks.toml` on a temp dir (3 shapes)                                            | 1 (2 leaks, exact literal allowed) |
| `bash -c 'source packaging/lib.sh; helper_team_line …'` (13 shapes)                                  | 0                                  |
| temp probe `crates/helper/tests/zz_probe_030.rs` removed                                             | 0                                  |
