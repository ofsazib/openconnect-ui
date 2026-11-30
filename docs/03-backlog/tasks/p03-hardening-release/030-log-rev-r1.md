verdict: FAIL
mode: normal
pass_sha: 98b159dac2f715b848e8d3f87f9da4b8989d6af6

# 030 — review, round 1 (normal, run: quick)

Full gate not run, by policy; scoped to the diff via test-related. Run level quick: no test-related,
no preflight, no baseline (spawn prompt). Read: task doc, plan (incl. Plan fix / Plan fix 2), both
plan-review logs, impl log (incl. final runs and security fix), `git diff origin/dev...HEAD`,
security-framework 3.7.0 `code_signing.rs`.

## 4.0 reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## New tests (4.1) and 4.2

| run                                                                                                                                                    | result                                                         |
| ------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------- |
| `ocui-core --lib ipc::peer` (T9–T11, bounds)                                                                                                           | 5/5 pass                                                       |
| `helper --lib` signature_tests, codesign, cli, listener, lib start/given/resolve (T1–T8, T12, T14, T15, T18–T22, T29, T37–T39, T40 unit, T13 flag set) | 39/39 pass                                                     |
| `helper --test signature --test manifest` (T13, T16, T17, T18 binary, T40)                                                                             | 6/6 pass                                                       |
| `agent --test release_check --test bundle_check` (T23–T28 + existing 028/017 rows)                                                                     | 33/33 pass                                                     |
| clippy (`-p ocui-core -p helper` lib/bins/signature/manifest; `-p agent --test release_check`), `-D warnings`                                          | 0                                                              |
| `make security`                                                                                                                                        | 0 (gitleaks x2, semgrep, cargo audit, cargo deny, osv-scanner) |
| 4.2 test-related                                                                                                                                       | not run: run level quick                                       |

## Plan-review findings checked against the code

| id                                  | result                                                                                                                                                                                                                                                                                                                                                                                     |
| ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| R1 (T38 red path)                   | holds: `signature_tests.rs:557` runs on `new_multi_thread().max_blocking_threads(5)`, 6 hung checks, Connect through the Tunnel's `spawn_blocking(verify)` within `WAIT`, fake calls == 4. Reviewer probe (same rig, `SignatureCheck::Enforced` with a 100-permit semaphore): calls == 5, a `spawn_blocking` does not run within 3 s (red); with the production 4 permits it runs (green)  |
| F1 (blocking pool)                  | holds: `signature.rs:1141-1177` permit acquired inside the timeout, moved into the blocking closure; T37 (call count 4, 5th refused, permits return); Known limit 4 in task §8                                                                                                                                                                                                             |
| F2 (G3 six APIs)                    | holds: clippy.toml lists exactly the six; T17 asserts the sets and no `allow-invalid`                                                                                                                                                                                                                                                                                                      |
| plan note: six clippy paths resolve | holds: reviewer lint probe fired each entry (8 errors: `set_pid` call and fn-pointer, `set_other`, `UCred::pid` method and UFCS, `SecStaticCode::from_path`, `SecCode::path`, `LocalPeerPid` on its `use`, through an alias `GuestAttributes as GA`); the fully qualified value `nix::sys::socket::sockopt::LocalPeerPid` in `getsockopt` is not reported (task §8 Known limit 9 names it) |
| F3 (threat line, limits 7–8)        | holds: task §8 limits 7, 8; plan G1 threat line                                                                                                                                                                                                                                                                                                                                            |
| F4 (T40, T39, T1 Subscribe/Connect) | holds: `tests/signature.rs::version_line_names_the_team` parses the real line with `lib.sh`; `verifier_build_error_fails_start`; T1 rows `queued Subscribe` / `queued Connect` with Tunnel verify count 0                                                                                                                                                                                  |

## Findings

### F1 — Exec-after-connect window is undocumented, and the ordering that closes most of it has no test

- Where: `crates/helper/src/server/signature.rs:1153` (token read before the permit and the
  blocking lookup), `connection.rs:38`; claims `README.md:144` ("serves only peers signed by that
  team as the app or the `ocui` CLI"), task §1 ("only if the process on the other end is our own
  signed Agent or CLI"), plan G1 threat line, task §8 Known limit 3.
- What: the audit token's pidversion changes on exec, so a token read _before_ the peer execs no
  longer resolves (NoGuest) — that is what refuses an unsigned process that connects, queues
  frames, then execs the signed Agent (forking a child that keeps the socket). The code reads the
  token at the start of `check_signature`, before the permit wait, so today the window is only
  connect → that `getsockopt`. Two gaps: (a) nothing tests that order: moving `token()` into the
  blocking closure or after the permit (a natural refactor) opens a working bypass (probe 1 below:
  token read after the exec → the exec'd image passes the requirement and the unsigned image's
  queued bytes are served, also with a forked child holding the fd); (b) the remaining window
  (exec completes before the Helper's accept-time token read) is in no Known limit or threat line,
  while README:144 and §1 state the property absolutely (`general.md` → _Claims and guards_).
- Reproduced: C probes in a temp dir (Apple `/bin/sleep` as the allowed-binary stand-in,
  requirement `anchor apple and identifier "com.apple.sleep"`), and an in-crate probe through
  `connection::handle` with the same SecCode calls as `SecVerifier`.
- Fixed looks like: (1) a test that pins the order, e.g. with all 4 permits held, the token
  closure has run (count 1) before the check times out, and a real-peer row: child connects, the
  Helper reads its token, child execs an Apple binary, a test-defined verifier whose requirement
  that binary meets → `NoGuest`, never `Ok`; (2) task §8 Known limit 10 + G1 threat line + README:144
  scope: "a peer that execs an allowed binary after connecting but before the Helper reads its
  audit token at accept is checked as that binary; frames it queued before the exec are then
  served". (Or a stronger mitigation, a design decision for the orchestrator/human.)
- Class: peer identity snapshot taken after the peer can change its image.
- needs permanent test (ordering). Probe 1 (C, server side): `accept`; `usleep(500ms)`;
  `getsockopt(s, SOL_LOCAL, LOCAL_PEERTOKEN)`; `SecCodeCopyGuestWithAttributes({audit: token})`;
  `SecCodeCheckValidity(req)` → 0. Client: `connect`; `write("HELLO…")`; [`fork` child keeps fd];
  `execl("/bin/sleep", …)`.

| shape                                                                                                                  | result                                                             |
| ---------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| token read 500 ms after accept, peer exec'd meanwhile                                                                  | check 0, served, queued bytes read (bypass if the order regresses) |
| same + forked child keeping the fd                                                                                     | check 0, served                                                    |
| token read at accept, peer execs 100 ms later, lookup after 500 ms (production order)                                  | pidversion changed; guest −67065 → refused                         |
| production timing, no server delay, peer execs right after connect (C, 20 tries)                                       | 0/20 served                                                        |
| real `connection::handle` path, attacker connect+Hello+Ping, fork, exec; flood 0 / 40 / 200 same-uid connections first | `PeerRejected` each (0/3)                                          |
| control: `/usr/bin/nc`, no exec                                                                                        | −67050 refused                                                     |

## Probes (new or differing from the impl log)

| probe                                                                                                                         | result                                                                |
| ----------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------- |
| T38 red: 100 permits on a 5-blocking-thread runtime, 6 hung checks                                                            | blocking task not run in 3 s, calls 5 (red); 4 permits: runs, calls 4 |
| `check_signature` token reader errors (NotConnected, Interrupted, WouldBlock, InvalidInput, Other) with an always-Ok verifier | `TokenUnavailable` each                                               |
| clippy six-API probe (see R1/F2 table)                                                                                        | 8 errors; FQ `LocalPeerPid` value not linted (Known limit 9)          |
| check time of a 400 MB ad-hoc bundle / 400 MB Mach-O peer (permit-hold amplification)                                         | 1.3–2.5 ms, no amplification                                          |
| exec-after-connect matrix                                                                                                     | F1                                                                    |

## Non-blocking notes

- accept: `SecStaticCode::path` (code_signing.rs:295) is not banned; a `SecStaticCode` is reachable
  only through the banned `from_path`, so it adds no lookup.
- process: Test table names drifted from the code: T23–T25 are one test
  `check_release_refuses_a_release_helper_without_a_matching_team_id`; T40's unit half is
  `cli::tests::version_text_names_the_team` (`version_text_for`, not `version_line_for`); T2's
  "`start_with` builds `Enforced` with 2 s" is covered by `check_bounds_are_two_seconds_and_four_permits`
  - `signature_check()`, not asserted on `start_with`'s output. Update the table rows.
- accept: `.gitleaks.toml` allowlist is the exact `^PLANTED-pw-030$` secret (impl log probe shows a
  sibling literal is still caught).

## Commands run

| command                                                                                                                                                                                                                      | exit                                                                             |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------- |
| `git fetch origin`                                                                                                                                                                                                           | 0                                                                                |
| `node scripts/test-evidence.mjs check --app app --task-doc <030>`                                                                                                                                                            | 1 (reuse: no)                                                                    |
| `make x CMD="cargo nextest run -p ocui-core --lib ipc::peer"`                                                                                                                                                                | 0                                                                                |
| `make x CMD="cargo nextest run -p helper --lib -E 'test(/signature_tests\|codesign\|cli::tests\|listener::tests\|tests::start\|tests::given\|tests::resolve/)'"`                                                             | 0                                                                                |
| `make x CMD="cargo nextest run -p helper --test signature --test manifest"`                                                                                                                                                  | 0                                                                                |
| `make x CMD="cargo nextest run -p agent --test release_check --test bundle_check"`                                                                                                                                           | 0                                                                                |
| `make security`                                                                                                                                                                                                              | 0                                                                                |
| `make x CMD="cargo nextest run -p helper --test zz_rev030_probe --no-capture"` (temp probe, deleted)                                                                                                                         | 0                                                                                |
| `make x CMD="cargo clippy -p helper --test zz_rev030_lint --locked -- -D warnings"` (temp probe, deleted)                                                                                                                    | 101 (expected: 8 disallowed errors)                                              |
| `make x CMD="cargo clippy -p ocui-core -p helper --lib --bins --test signature --test manifest --locked -- -D warnings && cargo clippy -p agent --test release_check --locked -- -D warnings && cargo fmt --all -- --check"` | clippy 0; fmt 1 only on another session's untracked probe file (not branch code) |
| `make x CMD="FLOOD={0,40,200} cargo nextest run -p helper --test zz_rev030_exec --no-capture"` (temp probe, deleted)                                                                                                         | 0                                                                                |
| C probes under /tmp (exec-after-connect, check timing; deleted)                                                                                                                                                              | —                                                                                |
| `node scripts/claims-scan.mjs`                                                                                                                                                                                               | 0                                                                                |
| `make x CMD="cargo fmt --all -- --check"` (rerun after the other probe file was removed)                                                                                                                                     | 0                                                                                |
