verdict: FAIL
mode: normal
pass_sha: cd74785

# 008 — review, round 1

run: quick · branch `task/008-capture-store-and-reuse-the-session-cookie` · base `origin/dev` (93359ae; `git fetch` failed: no network, so the local ref was used)

Full gate not run, by policy. Run level quick: no preflight and no `test-related`. Test evidence is the implementer's _Commands run_ (code unchanged since 265e6ff: `git diff --stat 265e6ff HEAD` touches only docs and logs) plus my probes.

## 4.0 test evidence (app)

```
reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:
```

(It is also `security_sensitive`, so it gets no reuse anyway. The check ran after the probe files were written; the reason doesn't depend on that.)

## New tests / 4.2

- New and changed tests: not rerun (quick). Evidence is the impl log rows at 265e6ff: core 93, helper lib 37, helper integration 32, agent 12, clippy, fmt. All have exit 0.
- Every §13 line, §8 case and §8b shape has a test in the diff, except the gaps in findings 1 and 2.
- Lint and types on touched crates: `cargo fmt --all --check` 0; `cargo clippy -p ocui-core -p helper -p agent --all-targets --all-features -D warnings` 0.
- 4.2 `test-related`: not run (quick).
- `make security`: exit 2. `.security-db` is missing in this worktree and the fetch needs network. Ran by hand instead: gitleaks git `origin/dev..HEAD` (12 commits) clean; gitleaks dir `crates docs` clean; semgrep with the main checkout's owasp-top-ten + rust packs on `crates` exit 0. No dependency or `Cargo.lock` change, so audit, deny and osv see nothing new. Not run: cargo-audit, cargo-deny, osv-scanner.

## Findings (most severe first)

### 1. State-matrix row missing: a cookie `Connect` while Running (plan _Threat & Probe Matrix_)

- Where: `crates/helper/src/tunnel/tests.rs:248` `connect_while_running_is_already_connected`. It still sends a password `Connect` only.
- What's wrong: the plan's state matrix says "`connect_while_running_is_already_connected` gets a cookie row". That row wasn't built. No test sends `Secret::Cookie` while a Tunnel runs, so the Connect{Cookie} × Running cell has no permanent test. The behaviour itself is right: my probe got `Refused{AlreadyConnected}` with one spawn.
- Fixed means: the test, or a table beside it, sends `cookie_cmd(COOKIE)` while Running → `Refused{AlreadyConnected}`, `spawned().len() == 1`, one version run. Also the reverse cell: a password `Connect` while a cookie run is Running.
- Class: every Connect × phase cell the plan names gets a test for each `Secret` kind.

| shape (real Helper, probe)                         | result                                             |
| -------------------------------------------------- | -------------------------------------------------- |
| cookie Connect while a password run is Running     | `Refused{AlreadyConnected}`, 1 spawn (pass)        |
| cookie Connect on an already-subscribed connection | `Error{Malformed}`, closed, nothing spawned (pass) |
| cookie Connect from another UID                    | `PeerRejected` (T32)                               |
| cookie Connect when Idle / after Disconnect        | spawns with `--cookie-on-stdin` (T02, T28)         |
| bad cookie shapes on a command connection          | `Malformed`, nothing spawned (T31)                 |

needs permanent test (probe, `crates/helper/tests`, uses `common`):

```rust
let fake = FakeDir::new(&[]);
let helper = Helper::start_with_pins(&fake.pins(), &[]);
assert!(matches!(call(&helper, &connect_body("pw")), Some(Reply::Connecting { .. })));
let _ = fake.wait_for("ready");
assert_eq!(call(&helper, &cookie_body("PLANTED-ck; x=1")),
           Some(Reply::Refused { error: TunnelError::AlreadyConnected }));
assert_eq!(fake.spawned().len(), 1);
```

### 2. Invariant _VPN credentials only in the Keychain_: no redacted-`Debug` test for 5 new secret-holding types

- Where: `crates/agent/src/runtime/cookies.rs:40` `KeeperMsg` (derived `Debug`); `crates/core/src/credentials/mod.rs:666` `NextAuth` (derived); `crates/core/src/tunnel.rs:138` `Effect::IssueCookie` (derived); `crates/helper/src/tunnel/mod.rs:143` `CookieIssued` (derived); `crates/core/src/openconnect/parser.rs:285` `LineReader` (custom `Debug`, and its buffer holds cookie bytes mid-line), plus `OutputParser`, which contains it.
- What's wrong: check d asks for "a test that asserts the redacted Debug output of every secret-holding type". The diff tests `SessionCookie`, `Signal::SessionCookie`, `Secret::Cookie` and `Reply::CookieIssued`, but not these 5. Today they're redacted by construction, because they delegate to `SessionCookie`'s `Debug`. A later field or hand-written `Debug` would leak with no test failing.
- Fixed means: for each type, a `{:?}` and `{:#?}` assertion holding a planted cookie (for `LineReader`/`OutputParser`, a planted partial line) that the output lacks it.
- Class: every type that holds a cookie value or cookie bytes has a redacted-Debug test.

| shape (probe)                                                 | result                                                           |
| ------------------------------------------------------------- | ---------------------------------------------------------------- |
| `KeeperMsg::Issued` `{:?}`/`{:#?}`                            | `cookie: SessionCookie([REDACTED])` (pass, untested)             |
| `NextAuth::Cookie`                                            | `Cookie(SessionCookie([REDACTED]))` (pass, untested)             |
| `Effect::IssueCookie`                                         | redacted (pass, untested)                                        |
| `helper::tunnel::CookieIssued`                                | redacted (pass, untested)                                        |
| `LineReader` / `OutputParser` with `PLANTED-partial` buffered | `LineReader { len: 15, discarding: false, .. }` (pass, untested) |
| `Request::Connect{Secret::Cookie}`                            | redacted (tested: T30 unit)                                      |

### 3. [wording] `Subscribe` doc omits `CookieIssued`

- `crates/core/src/ipc/message.rs:56`. Old: `/// Turns the connection into a stream of `StateChanged` events.` New: `/// Turns the connection into a stream of `StateChanged`and`CookieIssued` (task 008) events.`

### 4. [wording] Known limit 5 says "no cookie is captured", but a wrong one can be

- `docs/03-backlog/tasks/p01-mvp/008-capture-store-and-reuse-the-session-cookie.md:121` (and plan _Known limits_ 5). Old: `then no cookie is captured (full auth each time).` New: `then stdout line 1 may be other output (the vpnc-script's), which can pass the value rule and be stored; the gateway rejects it (one failed attempt, then full auth).`
- Probe: the parser in `PrintCookie` mode takes `Configured as 10.0.0.1, with SSL\n` as stdout line 1 and makes a 32-byte `SessionCookie`. Any printable script line does the same. With `STDBUF1` honoured (macOS 13+, verified below) the real cookie is line 1, so the code is right for the supported range.

## Probes (new or different from the impl log)

| probe                                                                                                                                                                                                                    | result                                                                               |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------ |
| real openconnect 9.21, `env -i PATH STDBUF1=L`, 127.0.0.1:9, no `--printcookie`                                                                                                                                          | progress (`POST …`) on stdout                                                        |
| same with `--printcookie`                                                                                                                                                                                                | stdout empty, every progress line on stderr (F2 confirmed)                           |
| `/usr/bin/sed` on a pipe: `STDBUF1=L` / `STDBUF1=l` / `_STDBUF_O=L` / none                                                                                                                                               | line at once / at once / at once / held (F4 confirmed)                               |
| `Secret` JSON siblings through `decode_request`: lowercase `cookie`, array, object, bool, duplicate `Cookie` key, Cookie+Password, `\u0000`, `'`, `\"`, `\n`, `\r`, `\u007f`, `\t`, ` `, ` v`, `" "`, string, null, `{}` | all `Malformed`; `{"Cookie":"v"}` and 4096 bytes accepted                            |
| `CookieIssued` reply siblings: 4097 bytes, `\u0000`, null, bad profile_id, lowercase type, duplicate `cookie`                                                                                                            | all `Malformed`; `a\\b; c=d` round-trips                                             |
| parser `PrintCookie` stdout: 4096 bytes + `\n` in a later chunk; split 1/4095                                                                                                                                            | one cookie                                                                           |
| parser: 4097 bytes split, CRLF, cut line 1 then valid line 2, empty line 1 then valid line 2, partial at EOF, NUL, TAB, lone `\n`                                                                                        | no cookie                                                                            |
| parser: valid line 1, then a partial line 2 at EOF                                                                                                                                                                       | one cookie (line 1)                                                                  |
| parser: `Configured as …` as stdout line 1                                                                                                                                                                               | taken as a cookie (finding 4)                                                        |
| real Helper: 4 subscribers opened at once (barrier), a 5th refused, 1 closed before the cookie, password run                                                                                                             | 3 live subscribers each got exactly one `CookieIssued` with the value and Profile id |
| real Helper: cookie run with a valid cookie as stdout line 1                                                                                                                                                             | no `CookieIssued`; `Connected` from stdout (Plain)                                   |
| real Helper: password run, empty line 1 + valid line 2                                                                                                                                                                   | no `CookieIssued`; `Connected` from stderr                                           |
| real Helper: password run, cookie on stderr only                                                                                                                                                                         | no `CookieIssued`                                                                    |
| keeper: Disconnect, Connect, Disconnect, late Issued                                                                                                                                                                     | dropped; then Connect, Issued, Rejected → gone                                       |
| `keeper_msg(Error{Lagged})`                                                                                                                                                                                              | `None`                                                                               |
| `test-counters` in a normal build (`cargo tree -e normal,features`)                                                                                                                                                      | absent from helper and agent (Cargo.toml:27 claim holds)                             |

State matrix: Connect{Password|Cookie} × {Idle, Running} × {allowed, other UID} is covered by T02, T28, T31, T32 and the probe above (the Running cookie row has no test: finding 1). `SessionCookie` × phase is T23. Keeper × {marked, unmarked} is T18–T20 plus the probe.

## Notes (non-blocking)

- defer → 011: a Profile edit that changes the server URL, protocol or authgroup should `delete_cookie` the same way a username change does. Otherwise a 010 reconnect could present the old gateway's Session cookie to the new server. §8 names only the username.
- accept: T29's `SpawnFailed`/`StdinFailed` row is folded into T27. These `TunnelError` variants have no payload, so they hold no value by construction.
- accept (flag: test counter): `live_cookies()` is a process-wide counter. T24–T26 depend on nextest's one-process-per-test; under plain `cargo test` they could race.
- accept: on stdout-buffering, select fairness and cookie/state ordering across the two subscriber channels, no requirement orders them, and the keeper's mark covers the Disconnect race (R11).
- note for the human, as the plan flagged: the locked spec §Vocabulary says the cookie comes "from `openconnect --authenticate`"; it now comes from `--printcookie`.
- An untracked `008-log-rev-r1-sec.md` appeared while I worked. It is not mine and I didn't touch it.

## Commands run

| command                                                                                                 | exit                                                                                                                                                                 |
| ------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `git fetch origin`                                                                                      | 128 (no network)                                                                                                                                                     |
| `git diff origin/dev...HEAD` (stat and per path)                                                        | 0                                                                                                                                                                    |
| `node scripts/claims-scan.mjs`                                                                          | 0 (88 lines; code/doc lines cleared per the impl log; Cargo.toml:27 checked with cargo tree)                                                                         |
| `make security`                                                                                         | 2 (`.security-db` missing; needs network)                                                                                                                            |
| `gitleaks git --log-opts=origin/dev..HEAD .`                                                            | 0                                                                                                                                                                    |
| `gitleaks dir crates docs`                                                                              | 0                                                                                                                                                                    |
| `semgrep scan` (owasp-top-ten + rust from the main checkout) `crates`                                   | 0                                                                                                                                                                    |
| `openconnect --printcookie` / plain against 127.0.0.1:9 (stream split)                                  | 1 (expected; output as above)                                                                                                                                        |
| `sed` STDBUF1 shell probe                                                                               | 0                                                                                                                                                                    |
| `make x CMD="cargo nextest run -p ocui-core --test rv008_probe"` (temporary probe, deleted)             | 0                                                                                                                                                                    |
| `make x CMD="cargo build -p helper -p ocui-test-support --bins"`                                        | 0                                                                                                                                                                    |
| `make x CMD="cargo nextest run -p helper --test rv008_probe"` (temporary probe, deleted)                | 100 first run (probe's own read-timeout helper), then the 4 probes pass; the subscribed-connection probe panicked in its own timeout helper after it got `Malformed` |
| `make x CMD="cargo nextest run -p agent --test rv008_probe"` (temporary probe, deleted)                 | 0                                                                                                                                                                    |
| `make x CMD="cargo tree -p helper -e normal,features -i ocui-core"`                                     | 0                                                                                                                                                                    |
| `node scripts/test-evidence.mjs check --app app --task-doc …008-….md`                                   | 0 (`reuse: no`)                                                                                                                                                      |
| `make x CMD="cargo fmt --all --check"`                                                                  | 0                                                                                                                                                                    |
| `make x CMD="cargo clippy -p ocui-core -p helper -p agent --all-targets --all-features -- -D warnings"` | 0                                                                                                                                                                    |
