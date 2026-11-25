verdict: FAIL
mode: normal
pass_sha: 0d624b954f580e1c549b8bec70e98fff5f8912ec

# 006 — review, round 1

run: quick · branch `task/006-helper-connect-disconnect-and-status-commands` · base `origin/dev` (0 commits behind)

Full gate not run, by policy; scoped to the diff via test-related. Run level quick: the reviewer runs no
tests and no `make` test or check target. Test results come from the implementer's final run (impl log:
292 run, 291 passed, 1 failed = KF-001, at 5617e4b; code unchanged since dc67438). Not run: preflight,
test-related: run level quick.

## 4.0 Reuse check (app)

reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried:

(`security_sensitive: true`: no reuse in any case.) New tests and test-related: not run (quick).

## Findings

### F1. `make security` fails: 4 blocking semgrep findings in the new fake-openconnect code

- Where: `crates/test-support/src/bin/fake-openconnect.rs:27` (`current_exe`), `:70` (`args_os`), `:99`
  (`current_exe`); `crates/test-support/src/fake.rs:54` (`current_exe`). Rules
  `rust.lang.security.current-exe.current-exe` (3) and `rust.lang.security.args-os.args-os` (1).
- Reproduce: `make security` → `security: failed: semgrep`, `4 Code Findings`, make exit 2. gitleaks,
  cargo-audit, cargo-deny, osv-scanner are clean. All four lines are new in this diff (the files are new),
  so origin/dev does not have them. Check h / stack-checks `app` line 1 ("`make security` passed").
- Fixed looks like: each line carries `// nosemgrep: <rule id>` with a one-line reason above it (the repo's
  precedent: `crates/agent/tests/keychain_main_thread.rs:28-29`), e.g. "a dev-only test fake locating its own
  temp dir; no security decision", and `make security` exits 0. No `.semgrepignore` widening (it is a closed
  list).
- Class: a new source file using an API the semgrep packs flag, in a crate `make security` scans.

| shape (same class, whole repo)                                                     | result                                          |
| ---------------------------------------------------------------------------------- | ----------------------------------------------- |
| `fake-openconnect.rs:27` `current_exe()`                                           | flagged (blocking)                              |
| `fake-openconnect.rs:70` `args_os()`                                               | flagged (blocking)                              |
| `fake-openconnect.rs:99` `current_exe()`                                           | flagged (blocking)                              |
| `fake.rs:54` `current_exe()`                                                       | flagged (blocking)                              |
| `fake-openconnect.rs:104` `vars_os()`                                              | not flagged                                     |
| `agent/tests/keychain_main_thread.rs:30` `env::args()`                             | suppressed (`nosemgrep` with reason): precedent |
| `core/tests/boundaries.rs:17`, `agent/src/platform/macos.rs:27,42` `env::var(_os)` | not flagged                                     |

### F2. [process] Test table names four tests that do not exist under those names

- Code and tests are right; the plan's Test table (`006-log-plan.md`) rows name tests that were merged or
  renamed (closed list item 5, a log row wrong). Found by `grep -rn "fn <name>\b" crates` for every row.
- Rows to change (file `docs/03-backlog/tasks/p01-mvp/006-log-plan.md`, Test table):
  - T45: `client_close_and_kill_leave_tunnel_running` → `tests/tunnel_e2e.rs::client_close_leaves_tunnel_running` (a) and `::killed_client_after_connecting_leaves_tunnel_running` (b)
  - T47: `planted_password_absent_from_helper_output` → covered inside `tests/tunnel_e2e.rs::sigterm_tears_down_before_exit_0` (trace level, stderr lacks the password; the T42 flow's stderr is not asserted)
  - T57: `platform::process::tests::spawn_runs_the_verified_path` → covered inside `tunnel::tests::valid_connect_spawns_pinned_binary_with_005_argv` (recorded `exe` canonicalized == the fake's pinned `openconnect`)
  - T58: "`helper` test fixture `fake_bin()`" → `ocui-test-support` `src/fake.rs` (test at `fake.rs:247`)

## Probes (all new; run against the debug `helper` + `fake-openconnect` at dc67438 code, Python client on the socket)

| #       | probe                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | result                        |
| ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------- |
| P1      | valid Connect → `Connecting{id}`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | pass                          |
| P2      | `ps -o args=` of the child: no password, `--passwd-on-stdin` present, `--` before URL                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | pass                          |
| P3      | child env == `PATH=/usr/bin:/bin:/usr/sbin:/sbin` only                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | pass                          |
| P4      | child stdin == password + `\n`, EOF                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | pass                          |
| P5      | `ps -E` of the child lacks the password                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | pass                          |
| P6      | client socket closed → new client `Status` `Running`, child alive                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | pass                          |
| P7      | Connect while Running → `Refused AlreadyConnected`, same connection then serves `Ping`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | pass                          |
| P8      | client sends `Disconnect` and closes at once → teardown still runs, `Status` `Idle`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | pass                          |
| P9      | Disconnect when Idle → `NotConnected`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | pass                          |
| P10–P12 | SIGTERM → exit 0; stderr (trace) lacks password and Profile values (`alice`, URL, group, name)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | pass                          |
| Q1      | 10 connections, barrier, Connect while `--version` held → 9 `AlreadyConnected` before the gate, 1 `Connecting`, 1 `version-*`, 1 child                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | pass                          |
| Q2      | 2 concurrent Disconnect while Running → both `Clean`, one `teardown_signal`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | pass                          |
| Q3      | Connect + Status during Stopping (ignore-int, production 10 s) → `AlreadyConnected`, `Running`; Disconnect → `Terminated` at 10.0 s, signals `INT` only                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | pass                          |
| Q4      | `exit=2` → client A `Status` `Exited{Code(2)}`, client B `Status` `Idle` (read once)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | pass                          |
| Q5      | password with `\"`, `\\`, `é`, `\t` escapes reaches stdin byte-exact                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | pass                          |
| Q6      | SIGTERM during Starting (verify held) → Helper waits, start finishes, SIGINT, child reaped, exit 0                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | pass (see N1)                 |
| Q7      | two SIGTERMs, ignore-int child → teardown completes (~10 s), exit 0, child gone                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | pass                          |
| Q8      | Helper SIGKILL → child keeps running                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | as documented (Known limit 2) |
| R1      | 41 hostile wire shapes after Hello (type not first, trailing bytes, two objects, duplicate `type`, `args:null`, secret extra/lowercase/array/null/number/byte-array, password 1025 B / escaped LF / escaped NUL / lone surrogate, profile string/null/array, auth_group `--script`, escaped-LF group, `--script` username, URL `--script`/`file://`/space, protocol case, timeout string/float, fingerprint `--script`, name null, missing username, Hello `"2"`, dup-type Disconnect, Status extra null, `type` number/null, `Exec`, `connect`, `"Connect "`, `Spawn{program,args}`, `{}`, `[Connect]`) → exact `Malformed` / `UnknownCommand` + close | pass                          |
| R2–R4   | nothing spawned (no `records/` entry); fresh connection `Pong`; stderr lacks the planted password                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | pass                          |
| R5–R9   | Connect before Hello → `OutOfOrder`; Hello v1/v3/v0/u32::MAX → `UnsupportedVersion` + close (following Connect unread); v2^32 → `Malformed`; second Hello → `OutOfOrder`; 65 537-byte Connect header → `FrameTooLarge`; zero-length → `Malformed`; nothing spawned                                                                                                                                                                                                                                                                                                                                                                                      | pass                          |
| S1–S2   | pins dir 0775: Connect → `OpenconnectUnavailable{Pin}`, concurrent Disconnect → `NotConnected`; connection stays open, `Idle`, no `version-*`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | pass                          |
| S3      | `--allowed-uid me+1`: Connect / Disconnect / Status / Hello → `PeerRejected` + close                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | pass                          |

State matrix (security_sensitive): command × phase × peer — phases Idle/Starting/Running/Stopping/Exited
probed for Connect (P1, Q1, P7, Q3, Q4), Disconnect (P9, S1, P8/Q2, Q3), Status (S2, Q1 era, P6, Q3, Q4),
Shutdown (P10, Q6, Q7); other peer S3. No row differs from the impl log.

## Checks

- a/a2 ACs and Test table: every AC, §8 edge, §8b shape and §13 line maps to an existing test (names: F2).
  Results from the implementer's final run (quick). Rows not reproduced by me: not run (quick).
- b §13: all lines covered or a holding N/A (UI thread, OS states → 014/QA, routes/DNS → QA §11).
- c Out of scope untouched (no Agent connect flow, cookie, output parsing, reconnect).
- d Invariants: Helper command set (T41/T49/T50/T51 + R1–R9, S3); VPN credentials only in the Keychain
  (P2–P5, P11, R4; Debug redaction T08); baseline: no new log field holds personal data (P12).
- f Spec terms and replies match §2 (`Connecting`, `Disconnected{how}`, `Status{state}`, `Refused{error}`).
- g Stack checks: no `unwrap`/`expect`/`panic!` outside tests in the new src; no `unsafe`; no blocking call in
  async (verify on `spawn_blocking`); the fake is not copied into the bundle (`bundle.sh:29` copies agent and
  helper only). `make security`: F1.
- h Security: gitleaks clean; semgrep F1. G5 `cfg(debug_assertions)` on the flag, its parser and
  `tunnel_config`; `verify_in` is `cfg(any(debug_assertions, test))`.
- i Claims: `claims-scan` lines `app.md:111` (G4 construction: `RunningChild::signal` → `kill(child.id())`,
  T31) and `app.md:162` (cfg attributes above) cleared as the impl log says; task-doc lines are Known limits.

## Notes (non-blocking)

- N1 (accept, flag: secret): SIGTERM during `Starting` lets the start finish, so openconnect is spawned and
  given the password, then SIGINTed at once (Q6). This is the approved machine table row; a later task could
  skip the spawn when the shutdown flag is set before `verify` returns.
- N2 (accept): an idle connection is closed after `--read-timeout-ms` (5 s, 000.01); 009's Agent must reopen
  a connection to ask `Status` (probes needed fresh sessions after the 10 s teardown).
- N3 (accept, flag: guard G3): a panic in the start task after the spawn would map to `SpawnFailed` and drop
  the child handle unsupervised; no panic path exists in `start` today.
- N4 (accept): `Deadline` and `ChildExited` ready in the same `select!` poll can report `Terminated` for a
  child that exited inside the SIGINT window (harmless; the zombie pid is still ours).
- N5 (accept): KF-001 (`ping_refuses_bad_replies`) known, tracking task `needed`; the diff only changes a
  different case of that test (line 178).

## Commands run

| command                                                                      | exit                        |
| ---------------------------------------------------------------------------- | --------------------------- |
| `git fetch origin`                                                           | 0                           |
| `git diff --stat origin/dev...HEAD`, `git diff origin/dev...HEAD -- <paths>` | 0                           |
| `make tools-up`                                                              | 0                           |
| `make x CMD="cargo build -p helper -p ocui-test-support --bins"`             | 0                           |
| `make security`                                                              | 2 (semgrep: 4 findings, F1) |
| `node scripts/test-evidence.mjs check --app app --task-doc <task doc>`       | 1 (reuse: no)               |
| `node scripts/claims-scan.mjs`                                               | 0                           |
| `python3 -I /tmp/rev006probe/{p1,p2,p2b,p3,p4,p5}.py` (probes above)         | 0 (all pass)                |
| `grep -rn "fn <name>\b" crates` per Test table row                           | 0 (F2)                      |
| `git rev-list --count HEAD..origin/dev`                                      | 0 (0)                       |
