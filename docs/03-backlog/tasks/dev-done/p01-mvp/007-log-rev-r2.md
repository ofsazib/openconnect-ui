# 007 — review log, round 2

verdict: PASS (scoped)
mode: scoped
pass_sha: f1ba6b7

run: quick · round 2 · size small · branch `task/007-parse-openconnect-output-into-connection-state-events` · base `origin/dev`. Code last changed at 17ec9d6.

Full gate not run, by policy. Run level quick: no preflight, no baseline, no `test-related`.

## 4.0 reuse check (app)

- The round 1 result was `reuse: no` (no `.test-evidence.json`). The writing run is blocked at quick, so no report exists yet.
- In this round the reviewer's test command ran directly (r1 F2).

## Results

| check | result |
| --- | --- |
| reviewer command at f1ba6b7, clean tree: fmt --check, clippy -D warnings, nextest for `ocui-core`, `helper` and `ocui-test-support` | exit 0; 327/327 passed (4 slow); T43 passed in 3.49 s |
| T43 + T35 + T34, `--stress-count 5` | 5/5 iterations passed |

## Findings

| r1 finding | status |
| --- | --- |
| F1: the never-reading clause of §13-5 / AC6 had no test | **closed.** T43 `never_reading_subscribers_leave_the_reader_every_event` (`crates/helper/tests/subscribe_e2e.rs:291`) covers it and asserts what the r1 probe asserted: 3 never-reading subscribers and 1 reader; the reader gets `Connecting` and then all 1000 `Connected` events in order; `Status` answers mid-stream and with the last IP after; `subscriber_write_failed` is logged; each stuck stream reaches EOF, and its whole frames are `Connecting`, then a strict in-order prefix, then at most a final `Lagged`. The Test table row is present and the Fix Round 2 row is filled. |
| F2: no test run in the review | **closed.** The command is no longer denied: exit 0, 327/327. |

There are no new findings.

### F1 class sibling table (rule: every clause of a §13 line has an asserting test)

| shape | result |
| --- | --- |
| §13-5 lagging clause: the reader gets everything (T34) | asserted; passed |
| §13-5 never-reading clause: the reader gets everything (T43) | asserted; passed ×6 |
| AC6 "neither blocks the Tunnel": `Status` answers during the stall (T34, T43) | asserted; passed |
| §13-5 "closed after the read timeout" (T35, T43 EOF) | asserted; passed |
| §13-5 fifth subscriber `TooManySubscribers` (T33, T35) | asserted; passed |

## Not reviewed (scoped)

- Everything outside r1 F1 and F2. Round 1 reviewed the rest of the diff; the round-2 code diff (`git diff 8128dbb f1ba6b7 -- crates`) is the T43 test and two test helpers only.
- The 005 flaky-test fix and the security pass log (`007-log-rev-r1-sec.md`) were not re-reviewed.

## Notes

- **defer** (none). The writing run (`make test` evidence) is still pending because of the quick run level. It is the orchestrator's _Final runs_ item, not a finding.

## Commands run

| command | exit |
| --- | --- |
| `git pull --ff-only` | 0 (up to date) |
| `git diff 8128dbb HEAD -- crates <plan>` | 0 |
| `make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo nextest run --workspace -E 'package(ocui-core) \| package(helper) \| package(ocui-test-support)'"` | 0 (327/327) |
| `make x CMD="cargo nextest run -p helper --test subscribe_e2e --stress-count 5 -E 'test(/never_reading\|slow_subscriber_lags/)'"` | 0 (5/5) |
