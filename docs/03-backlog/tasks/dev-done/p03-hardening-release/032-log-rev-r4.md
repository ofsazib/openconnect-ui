verdict: PASS
mode: normal
pass_sha: 9c65f98

# 032 — code review, round 4

run: quick · security_sensitive · base origin/dev (HEAD..origin/dev = 0) · round 4 (round-2 rules apply). The full gate was not run, by policy. Run level quick: no preflight, no baseline and no test-related. No `.test-evidence` files exist, so I reran the new and affected tests myself through `make x`.

## 4.0 reuse check (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## New tests / affected sets

- fmt `--check` and clippy `--workspace --all-targets -D warnings`: pass.
- Batch `package(ocui-test-support) | helper (kind(lib) minus KF-007, killswitch_e2e, hostile, tunnel_e2e, subscribe_e2e)`: 208/208 pass at idle. Run 3 more times under 24 `yes` burners on 12 CPUs (load average 17, then 42, then 59): 208/208 pass each time. That is 3/3 for every round-4 row (`budget::tests::*`, `budget_matches_the_test_support_bounds`, `e2e_waits_come_from_the_budget`), for r3 F1's `runner_fixed_argv_stdin_env` and `boot_id_runner` (16.6–17.5 s), for `stalled_pfctl_times_out_and_is_reaped` (13.5–13.9 s), for T45, T29 and `disconnect_in_every_phase_clears` (14.7–15.4 s), and for KF-013 and KF-014.
- helper `binary(install_script)` + ocui-core `test(/killswitch/)`: 78/78 pass.
- `make security`: exit 2 (make), from gitleaks (commits) only. Its 3 hits are in `bd573f6`, `16d8f7b` and `1dbdc1a`, all on `task/030-…`, and none is an ancestor of HEAD. `gitleaks git --log-opts=origin/dev..HEAD` finds no leaks. cargo audit, cargo deny, osv and semgrep pass. This was already noted in r3.

## Earlier findings re-checked

| finding                                                       | status                                                                                                                                                                                                                                                                                           |
| ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| r3 F1 (`pf_tests::soon()` 5 s on a fresh script's first exec) | Fixed. Every fake script in the task's tests is now written by `budget::write_script`, which warms it before returning. `pf_tests` uses one warmed recorder per test and switches rows through a sourced `tail` file. Non-stall runs get `deadline()` (110 s). Both tests passed 3/3 under load. |
| r2 F1 (arm wait shorter than the pf budget)                   | Still fixed. The bounds now come from `budget`. A const assert fails the build unless `ARM_WAIT + VERSION_RUN < TEST_WAIT < PER_TEST`, and helper/e2e mirror tests pin `TEST_BUDGET`, `TEST_ARM_WAIT`, `NO_LOAD_DEADLINE` and `NO_LOAD_DEADLINE_SECS` to it.                                     |

Class check ("a wait shorter than the budget of the work it waits on"): I walked every timed call and wait in `pf_tests`, `fake_pf`, `tunnel::killswitch_tests`, `killswitch_tests`, `killswitch_e2e` (`session`, `status`, `kill_switch_off` all set the read timeout to `TEST_WAIT`) and `common::READY_WAIT` against the plan's Fix Round 4 sibling table. No wait shorter than its work remains. The only `Duration` literals left are the 300 ms teardown and arm-wait stall rows, which wait on a held gate, and the value assertions.

## KF-013 / KF-014 attribution

The implementer's attribution holds: these are pre-existing task-006 harness flakes, not regressions from this task.

- `tunnel_e2e` and `subscribe_e2e` start a non-root Helper without `--test-killswitch-dir`, so the kill switch is `Unavailable`. The handle has no worker in that case and answers `Disarm`/`Clear` itself with `Ok(())` (`killswitch.rs` `done()`, the `None` arm). No program runs and no wait is added before `verify()`.
- 032 changes those files only by the `Status { state, .. }` pattern and two `false` JSON fields. In `common/mod.rs` it raises the `ready` wait (10 → 110 s) and adds the two profile fields.
- KF-013 (`disconnect_while_connect_pending`) already flaked in 014's review, note N1 (`dev-done/p01-mvp/014-log-rev-r1.md:97`). The mechanism is the same: session B sits idle for longer than the Helper's 5 s read timeout while the fresh fake's first `--version` runs.
- Both tests passed 3/3 in my batches under load. Keeping the rows open, each with a tracking task, is right.

## Probes (new or different from the impl log)

| probe                                                                                               | result                                                                                                                                              |
| --------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| the batch above × 3 under 24 CPU burners, load average up to 59                                     | 624/624 pass                                                                                                                                        |
| const assert with `VERSION_RUN` set to 60 / 68 / 69 (standalone rustc copy of the expression)       | 60 builds; 68 and 69 fail the build (fails closed at `ARM_WAIT + VERSION_RUN = TEST_WAIT`)                                                          |
| `Unavailable` Disarm path for the non-kill-switch e2e tests                                         | answered in-thread with `Ok(())`, no worker (code path and passing tests)                                                                           |
| `ocui-test-support` kind in the helper                                                              | dev-dependency only; the release Helper does not link `budget`                                                                                      |
| doc numbers (30 s, 62 s, 75 s, `PF_WAIT`) across crates, the specs, the task doc and known-failures | none left; `app.md` says 20 s, matching `TEST_BUDGET`                                                                                               |
| warm line vs production argv                                                                        | the fake's warm guard checks `$1 = --ocui-warm`; `PfCommand` argvs and `-n kern.bootsessionuuid` never begin with it, and only fakes carry the line |
| gitleaks origin/dev..HEAD                                                                           | no leaks                                                                                                                                            |

## Findings

None blocking.

## Non-blocking notes

- accept: `TEST_WAIT` bounds each single wait, not a test's total. A test with several waits relies on nextest's 120 s kill (a stated limit in the plan). The longest kill-switch test took 15.4 s under load 59.
- accept: `common::READY_WAIT` (110 s) now covers every harness Helper start, not only kill-switch ones. It is a safety net only and does not hide a failure (the `ready` line is still asserted).
- defer (KF-013/KF-014 tracking task): move the task-006 harness waits onto `budget` or warm `FakeDir`'s openconnect copy.
- note: the gitleaks commit scan fails on task/030 refs in the shared repo (as in r3). This needs tracking against 030 or the scan's ref scope.
- claims: `claims-scan` lists 271 lines. The round-4 claim lines (`budget.rs` module, `write_script`/`warm`, `wait_until`, `shared_scripts`, `pf_tests` `script`/`recorder`, `TEST_BUDGET` 20 s, `READY_WAIT`, `session`) are cleared as `032-log-imp-r4.md` → Notes says, by tests I ran in this round.

## Commands run

| command                                                                                                                                                                                                                                                                                       | exit                                     |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------- |
| git fetch origin                                                                                                                                                                                                                                                                              | 0                                        |
| node scripts/test-evidence.mjs check --app app --task-doc <032 task doc>                                                                                                                                                                                                                      | 1 (reuse: no)                            |
| make tools-up                                                                                                                                                                                                                                                                                 | 0                                        |
| make x CMD="cargo fmt --all --check && cargo clippy --workspace --all-targets --locked -- -D warnings"                                                                                                                                                                                        | 0                                        |
| make x CMD="cargo nextest run -p ocui-test-support -p helper --no-fail-fast -E 'package(ocui-test-support) \| (package(helper) & ((kind(lib) & !test(each_failure_line_sets_the_exit_reason)) \| binary(killswitch_e2e) \| binary(hostile) \| binary(tunnel_e2e) \| binary(subscribe_e2e)))'" | 0 (208/208)                              |
| same, × 3 under 24 `yes` burners                                                                                                                                                                                                                                                              | 0 ×3 (208/208 each)                      |
| make x CMD="cargo nextest run -p helper -p ocui-core -E 'binary(install_script) \| (package(ocui-core) & test(/killswitch/))'"                                                                                                                                                                | 0 (78/78)                                |
| make security                                                                                                                                                                                                                                                                                 | 2 (gitleaks commits: task/030 refs only) |
| gitleaks git --log-opts=origin/dev..HEAD .                                                                                                                                                                                                                                                    | 0                                        |
| node scripts/claims-scan.mjs                                                                                                                                                                                                                                                                  | 0                                        |
| rustc probe of the const assert (temp dir, deleted)                                                                                                                                                                                                                                           | 0 / build-fail as expected               |
