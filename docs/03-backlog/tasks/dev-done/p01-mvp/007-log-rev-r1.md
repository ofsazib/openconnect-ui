# 007 — review log, round 1

verdict: FAIL
mode: normal
pass_sha: 8128dbb

run: quick · round 1 · branch `task/007-parse-openconnect-output-into-connection-state-events` · base `origin/dev` (0 commits behind)

Full gate not run, by policy. Run level quick: no preflight, baseline or `test-related`.

## 4.0 reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## New tests (4.1) and 4.2

- 4.1 was not run. Both attempts (`make x CMD="cargo fmt --all --check && cargo clippy … && cargo nextest run … -E 'package(ocui-core) | package(helper) | package(ocui-test-support)'"` and the narrower `make x CMD="cargo nextest run -p ocui-core"`) were denied by the Claude Code permission classifier. The orchestrator log records the same denial at step 4.
- 4.2 (`test-related`): not run, because the run level is quick.
- Instead, behaviour was probed through the **prebuilt** `target/debug/helper` (08:57, after db1c1f3; later commits are test- and doc-only) and `target/debug/fake-openconnect`. 32 probes ran; all behave as the spec says (table below).
- `make security`: exit 0 ("security: all scanners passed").

## Findings

### F1: The never-reading-subscriber case of §13-5 / AC6 has no test that the other subscribers still get every event

- **Where:** `crates/helper/tests/subscribe_e2e.rs:232` (T35 `never_reading_subscribers_are_closed_after_the_deadline`).
- **What's wrong:** §13-5 says "given one that never reads, then it is closed after the read timeout; **in both cases the others still receive every event**". AC6 says "neither blocks the Tunnel or other subscribers". T35 fills all 4 slots with stuck subscribers, so no subscriber is left to read. It only asserts that a fifth `Subscribe` succeeds eventually and that `subscriber_write_failed` was logged. The lagging case does have this check (T34), but the never-reading case does not, and the Test table marks T35 `pass` for the §13-5 line.
- **How reproduced:** reading T35's assertions. The behaviour itself holds. Probe `probe2.py` (below) used 3 never-reading subscribers (SO_RCVBUF 1024) plus 1 reader, `--read-timeout-ms 500` and 1000 paced `Configured as` lines. The reader got all 997 distinct changes in order, `Status` answered `Connected`, and all 3 stuck subscribers were closed.
- **Fixed looks like:** T35 (or a sibling test) holds 3 stuck subscribers plus 1 reading subscriber. It asserts that the reader receives every `Connected` event in order and that `Status` answers on another connection while the stuck ones are being closed. Change the Test table row to match.
- **Class:** a §13 line with two clauses, where the test covers only one clause.
- **needs permanent test:** yes. Probe sketch (Python, against the debug helper): 3 × `subscribe()` that never read, plus `reader = subscribe()`; then Connect; open the gate; read `reader` until the last address; assert the count equals the number of distinct lines and the order is the same; then `Status` on a new connection.

| shape | result |
| --- | --- |
| 3 stuck + 1 reader, 1000 events, timeout 500 ms | reader got every change in order; stuck ones closed |
| `Status` on a fresh connection during the above | answered `Connected` |
| 4 stuck, fifth `Subscribe` (T35 as built) | covered by T35 |
| lagging reader + reading reader (T34) | covered by T34 |
| 4 subscribed + `Status` | `Status` answers (probe) |

### F2: AC1–AC8 not verified by a test run in this review (the permission classifier blocks the 4.1 run)

- **What's wrong:** the step-4.1 rule requires a run of the tests the diff adds or changes, plus lint and types on touched files. I could not run them because `make x` (cargo) is denied twice in this session. A claim holds only once a test has run it. The implementer's 326/326 at 240b2bd is the only test evidence, and no `.test-evidence.json` exists.
- **Fixed looks like:** a human allows `make x CMD=…` for the reviewer, or runs `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo nextest run --workspace -E 'package(ocui-core) | package(helper) | package(ocui-test-support)'"` at 8128dbb and gets exit 0. No code change is needed for this item.
- **Class:** verification blocked by the environment. This is not on the `[process]` closed list, so it is not tagged.

## Probes (new; not in the impl log)

| probe | result |
| --- | --- |
| `{"type":"Subscribe","x":1}`, `"x":null`, duplicate `type` | `Malformed` |
| `subscribe`, `Subscribe ` (trailing space), `SUBSCRIBE` | `UnknownCommand` |
| whitespace around the JSON, trailing `\n` | accepted (`StateChanged`), same as other commands |
| Subscribe before Hello; `Hello{1}` | `OutOfOrder` + EOF; `UnsupportedVersion` |
| after Subscribe: zero-length header, oversize header, `Subscribe` again, `{"Subscribe":{}}`, non-JSON bytes, `Ping` | `Malformed` / `FrameTooLarge` / `Malformed` ×4, then EOF |
| after Subscribe: 1 header byte then stall | closed without a reply at 5.00 s (default read timeout) |
| half-closed (SHUT_WR) subscriber | slot freed; a new `Subscribe` succeeds |
| 5 overlapping `Subscribe` (barrier, separate connections) | 4 `StateChanged`, 1 `TooManySubscribers` |
| `Status` with 4 slots held | answers |
| stderr `Configured as` / `Connected as`, `999.1.1.1`, `fe80::1%en0`, 70 000-byte line ending in `Configured as 10.9.9.9`, then stdout `Configured as 10.0.0.9`, stderr `Login failed.` + `Failed to complete authentication` + `Cookie was rejected…` | events `Idle, Connecting, Connected(10.0.0.9), Exited(AuthFailed)`; first failure kept; the cut line yields nothing |
| `Status` while subscribed after the exit | reply `Exited`, then event `Idle` |
| `--log-level trace` Helper stderr during the above | no IP, pin, line text, username or password; `state_changed` present |
| hint + `    --servercert <pin>` | `CertUntrusted`, captured pin == printed pin |
| hint + pin with CRLF; hint, blank line, pin; hint + pin on stdout | `Exited{Code(1)}` |
| mismatch line valid / with `$(…)` pin | `CertMismatch` / `Exited{Code(1)}` |
| `Login failed` recorded while Connected, then `Disconnect` | `Disconnected{Clean}`, ends `Idle` (not `Exited`) |
| 3 never-reading subscribers + 1 reader, 1000 events | see F1 |

## Notes (non-blocking)

- **accept** (task 005 test change, outside 007's Scope): `openconnect_tests.rs` / `openconnect.rs` add a test-only `NO_LOAD_DEADLINE` (60 s, `#[cfg(test)]`) and `verify_in_unhurried`. Production `verify` / `verify_in` keep `VERSION_DEADLINE` (5 s). The flood test no longer bounds wall-clock time, but a blocked child still fails it (`VersionTimeout` after 60 s, which no row expects). Each timeout test keeps the `>= 5 s` lower bound and the "both pids gone" check. The upper bound is relaxed from 7 s to 30 s, with a 300 s hold. This is weaker on latency, but host load can no longer decide the result. Flag: it changes a wait.
- **accept:** Known limit 3 (gateway text on stderr that exactly matches a P2–P6 shape). It is bounded: the Helper only updates the reported state, and 013 shows the pin as unverified.
- **accept:** the subscribed connection's header wait has no deadline (R9, Known limit 5). Flag: a wait. Probed: write-deadline closure works.
- Observed during the review: another session left untracked `crates/core/tests/zz_rev007_probe.rs` and `crates/helper/tests/zz_rev007_probe.rs` (09:02, "task 007 security pass") in this worktree. They are not this reviewer's, and I did not touch them. The tree was clean at the 4.0 check.
- Claims scan: the only non-task-doc line is `app.md:111`. It matches the code (`MAX_SUBSCRIBERS` 4, `SUBSCRIBER_QUEUE` 64, `Lagged`, frame after `Subscribe` → error + close; probed).
- Log-site scan: `grep` for `?state|?reason|?signal|?pin|?ip|?reply|?input` in the non-test `tracing::` calls of `crates/helper/src` finds nothing.

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin` | 0 |
| `git diff --stat origin/dev...HEAD`; `git diff origin/dev...HEAD -- <files>` | 0 |
| `node scripts/test-evidence.mjs check --app app --task-doc <task doc>` | 1 (reuse: no) |
| `make tools-up; make x CMD="cargo fmt … && cargo clippy … && cargo nextest run …"` | denied (permission classifier) |
| `make x CMD="cargo nextest run -p ocui-core"` | denied (permission classifier) |
| `python3 -I /tmp/rev007/probe.py` (prebuilt helper + fake) | 0 (31 rows; 1 row mis-expected by me: 5 s is the default read timeout, so the behaviour is correct) |
| `python3 -I /tmp/rev007/probe2.py` | 0 |
| `make security` | 0 |
| `node scripts/claims-scan.mjs` | 0 (93 lines; 1 outside the task docs) |
| `git rev-list --count HEAD..origin/dev` | 0 (0) |
