# 041 — review round 1

verdict: FAIL
mode: normal
pass_sha: e80ac3be0136a4976f7c701802212f91ad664f99

run: quick · round 1 · base origin/dev (0 commits ahead of HEAD)

Full gate not run, by policy; scoped to the diff. Run level quick: the reviewer runs no tests (AGENT-RULES _Run level_ → Reviewer). Evidence is the implementer's _Commands run_ (af4315e) and the final-runs row in `041-log-orch.md` (post-merge 12d4e0c; HEAD differs from it only by task log files).

## 4.0 Reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## New tests and 4.2

- New and changed tests: not run (quick). Evidence: impl `af4315e` 138/138 (load 16→11) covering `verify_in_unchecked_skips_the_copy_check`, `no_load_copy_check_is_the_budget`, `budget::tests::bounds`, `fake_bin::set_modes_applies_to_the_next_run`, `waits_come_from_the_budget`, `tunnel::`, `platform::copy_check::`, `openconnect::copy::`; 3 loaded `tunnel::` runs 73/73 at load 45–56; post-merge 141/141 and 3 loaded runs 74/74 at load 44.9–51.2 (orch timeline only).
- 4.2 test-related: not run (quick).
- Test-table coverage of each new test read against its row: the assertions match the rows (design 1, design 2, `set_modes`, `paths`).

## Findings (most severe first)

### F1 — Section 2's measurement is not delivered; the cited stand-ins do not measure copy-check time (blocking)

- Where: task doc §2 bullet 1 ("Measure each affected test's time spent in the copy check under load (impl log table)"), §1 ("Measure and fix"); plan Test table row `§2 measure under load` marked `pass`; plan:9 cause sentence; `041-log-imp-r1.md:27` (_Not run_).
- What's wrong: no figure anywhere gives the time the copy check took, before or after the change. The stand-ins measure other things: KF-007's 37.6–49 s is the whole 70-run test's time at low load (copy, hash, first exec and check together); 031 imp r3 row 16 / rev r3 N1 list three failures at load 58 with no failure message or duration. The plan's cause ("passes 5 s → `CopyTimeout` → `OpenconnectUnavailable`") is read from code, and the implementer's own data partly contradicts it: with the copy check already off the path, `shutdown_during_probe` still failed at 10.45 s on `FAKE_WAIT` ("the fake never wrote ready", `041-log-imp-r1.md:54`). So which of the three N1 failures the copy check ever caused is unknown, and the row's `pass` overstates what was run.
- Reproduced: read-only. `grep -n "load 58" .../031-log-imp-r3.md` gives names only. No log has a copy-check time.
- Fixed looks like one of these: (a) a measurement in the impl log: on `origin/dev` code (scratch worktree, no source edit), `tunnel::tests` under load ≥ 40, each failing test's message (`OpenconnectUnavailable{CopyTimeout}` vs a `FAKE_WAIT` / probe-deadline message) and its duration, plus the copy check's own time (the instrumented run, if the human grants the permission that was refused); or (b) an orchestrator/human scope decision recorded in the task doc that accepts the post-fix table as the measurement. With (b), the plan:9 cause sentence and the Test table row are reworded to "unconfirmed". The code fix itself needs no change.
- Class: a scope deliverable replaced by a stand-in that measures something else.

| shape                         | result                                                               |
| ----------------------------- | -------------------------------------------------------------------- |
| KF-007 figure (43–49 s alone) | whole-test time at low load; no copy-check share                     |
| 031 imp r3 row 16 (load 58)   | names and FAIL/TIMEOUT only; no message, no time                     |
| 031 rev r3 N1                 | asks for this same measurement; gives none                           |
| impl post-fix table (af4315e) | per-test time with the check off the path; no copy-check time        |
| impl pre-wait-fix run 1       | `shutdown_during_probe` failed on `FAKE_WAIT`, not on the copy check |

### F2 — [wording] `budget.rs` says `TEST_WAIT` is the kill-switch tests' bound; `tunnel::tests`, `otp_tests` and `suspend_tests` now use it too

- `crates/test-support/src/budget.rs:49`: old `/// The bound of each single wait in the kill-switch tests: [`PER_TEST`] less 10 s.` → new `/// The bound of each single wait in the Helper's kill-switch and tunnel tests (\`tunnel::tests\` \`WAIT\`, task 041): [`PER_TEST`] less 10 s.`
- `crates/test-support/src/budget.rs:15`: old `//! - [`TEST_WAIT`] bounds each single wait in these tests (a reply, a log line, a state).` → new `//! - [`TEST_WAIT`] bounds each single wait in these tests and in \`tunnel::tests\` (a reply, a log line, a state).`

### F3 — [wording] The guard's closed caller list in the plan is wrong

- `041-log-plan.md:23` allow-list: old `callers: \`tunnel/tests.rs::config_for\`, \`tunnel/killswitch_tests.rs::start\`, \`platform/process.rs\` tests (closed list)`→ new`callers: \`tunnel/tests.rs::config_for\`, \`tunnel/killswitch_tests.rs::start_with\`, \`platform/process.rs\` tests, \`platform/openconnect_tests.rs::verify_in_unchecked_skips_the_copy_check\` (closed list)`. The code is right: `grep -rn verify_in_unchecked crates` lists exactly these four.

### F4 — [process] The post-merge final-runs evidence has no _Commands run_ rows

- (5) A log row is missing. `041-log-orch.md` timeline row "2026-12-01 11:39 | 4 | task-implementer (Sonnet, final-runs)" summarizes the runs (141/141, 74/74 at load 44.9–51.2, `make security` 0) but gives no command lines or per-run exits. To close it, append the final-runs `| command | exit | SHA |` rows (SHA 12d4e0c / 448412a) to `041-log-imp-r1.md` → _Commands run_.

## Probes (4b; read-only, quick)

| probe                                                                                   | result                                                                                                                                                                        |
| --------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `verify_in_unchecked`, `verify_in_unhurried`, `NO_LOAD_COPY_CHECK` gated `#[cfg(test)]` | yes (openconnect.rs:164–197); `ocui-test-support` is a `[dev-dependencies]` entry, so a non-test build cannot even name `budget`                                              |
| non-test build compiles without them (guard by construction)                            | impl's `cargo check --workspace --all-targets --no-default-features` and clippy `--all-targets`, exit 0 at af4315e                                                            |
| sibling bypass: debug `--test-openconnect-dir` path                                     | `lib.rs:196` → `verify_in` with the real check and `COPY_CHECK_DEADLINE`; unchanged                                                                                           |
| sibling: production `verify()`                                                          | unchanged; `COPY_CHECK_DEADLINE` (core copy.rs:22) unchanged, `copy_tests.rs:529` still asserts 5 s                                                                           |
| sibling: new non-test `CopyLayout::paths()` widens who can build `CopyPaths`            | no: `CopyPaths` fields were already `pub(crate)`; behaviour of `check_copy` unchanged                                                                                         |
| 5 s refusal still covered (AC 2)                                                        | `copy_check_tests.rs` not in the diff; `check_past_deadline_times_out` (asserts 5 s + `CopyTimeout`) and `stalled_checks_capped` unchanged                                    |
| copy-check refusal tests still on the real check                                        | `verify_failure_is_unavailable_and_spawns_nothing`, `probe_verify_refused_spawns_nothing` → `config_checked_for`; the 7 `copy_check_tests` callers keep `verify_in_unhurried` |
| leftover literal waits in `tunnel/` after the 031.02 merge                              | `grep FAKE_WAIT\|from_secs(10) crates/helper/src/tunnel` → none                                                                                                               |
| const asserts hold the sums                                                             | budget.rs `COPY_CHECK_RUN + VERSION_RUN < TEST_WAIT` (30+60<110); tests.rs `VERSION_RUN + NO_LOAD_PROBE < WAIT` (60+40<110)                                                   |

## Notes (non-blocking)

- defer → new Bug task (create-task; flag: wait, race test): `platform::openconnect::tests::slow_version_times_out_and_is_killed` (its doc says "A race test: never a flake") failed at load 48 in the impl run (5.06 s, pid file never written). The cause is in the test: its timed `--version` is the fake's first run, against `budget.rs`'s "no timed call is a fake's first run" rule. A race test, so it can't be a known failure. Plan Known limit 3 names it, but no task tracks it.
- accept: plan:5 "no production code path … changes". `check_copy` now returns `layout.paths()`, a behaviour-preserving refactor, not a timeout change.
- accept: plan:15 says the 70-run test's "assertions are unchanged". They are a superset: two `Status` asserts were added per run.
- accept: `openconnect.rs:191` typo "files reads" → "file reads".
- Claims list (`claims-scan`, 19 lines): cleared as the impl log says, except plan:9 (F1) and plan:23 (F3).

## Commands run

| command                                                                                                                                                 | exit          |
| ------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------- |
| `git fetch origin`                                                                                                                                      | 0             |
| `git diff origin/dev...HEAD` (stat + full)                                                                                                              | 0             |
| `node scripts/test-evidence.mjs check --app app --task-doc docs/03-backlog/tasks/tooling/041-tunnel-tests-fail-under-host-load-since-the-copy-check.md` | 1 (reuse: no) |
| `node scripts/claims-scan.mjs`                                                                                                                          | 0 (19 lines)  |
| `git rev-list --count HEAD..origin/dev`                                                                                                                 | 0 (0)         |
| `grep` / `sed` read-only probes above                                                                                                                   | 0             |
