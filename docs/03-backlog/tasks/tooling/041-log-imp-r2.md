# 041 — implementer round 2

run: quick · mode: fix · size: small · review: `041-log-rev-r1.md` (F1; F2–F4 applied by the orchestrator in 15111cd)

## Commands run

| command                                                                                                                                                                    | exit              | SHA                |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------- | ------------------ |
| `git archive origin/dev \| tar -x -C <scratch dir outside the repo>` (unchanged, no source edit or instrumentation; `grep -c verify_in_unchecked` = 0)                     | 0                 | origin/dev a62f9e5 |
| scratch: `make x CMD="cargo nextest run --workspace --all-features --locked --no-run"` (its own `target/`)                                                                 | 0                 | a62f9e5            |
| load: same generator as round 1 (two looping `cargo build -j 16` of the workspace, own target dirs), stopped after the runs                                                | —                 | —                  |
| scratch run 1: `make x CMD="cargo nextest run --workspace --all-features --locked --test-threads 3 -E 'package(helper) & kind(lib) & test(/tunnel::/)'"`, load 46.4 → 64.9 | 0 (73/73, 3 slow) | a62f9e5            |
| scratch run 2 (same), load 64.9 → 54.0                                                                                                                                     | 0 (73/73, 1 slow) | a62f9e5            |
| scratch run 3 (same), load 54.0 → 63.0                                                                                                                                     | 0 (73/73, 1 slow) | a62f9e5            |

Files edited: `041-log-plan.md` (plan:9 and :10 cause sentences, Test table row `§2 measure under load`, Known limit 4).

## Not run

| what                           | why                                                                             |
| ------------------------------ | ------------------------------------------------------------------------------- |
| preflight, test-related        | run level quick                                                                 |
| instrumented copy-check timing | denied by the permission classifier in round 1; not tried again (Known limit 4) |
| code tests on the branch       | no code changed this round; round 1 / final runs at 448412a stand               |

## Class sweep

| finding | class                                                                   | siblings checked                                                                                                                                                                                                                | fixed / tested |
| ------- | ----------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------- |
| F1      | a scope deliverable replaced by a stand-in that measures something else | the plan's other cause sentence (plan:10, `each_failure_line…`) and the Test table row: both now cite measured runs and say what is confirmed and what is not; `grep -n "CopyTimeout\|load 58\|KF-007" 041-log-plan.md` checked | reworded       |

## Notes

### Unchanged origin/dev under load (a62f9e5, `tunnel::`, 73 tests)

| test                                               | run 1                                                                             | run 2                                        | run 3                                   | failure                       |
| -------------------------------------------------- | --------------------------------------------------------------------------------- | -------------------------------------------- | --------------------------------------- | ----------------------------- |
| `each_failure_line_sets_the_exit_reason`           | 112.6 s                                                                           | 95.0 s                                       | 97.3 s                                  | none (nextest kills at 120 s) |
| `ten_concurrent_probes_one_runs` (concurrency)     | 2.3 s                                                                             | 2.1 s                                        | 16.9 s                                  | none                          |
| `spawn_failure_is_spawn_failed_and_idle`           | 0.97 s                                                                            | 0.89 s                                       | 0.66 s                                  | none                          |
| `shutdown_during_probe`                            | 0.93 s                                                                            | 1.05 s                                       | 0.71 s                                  | none                          |
| `verify_failure_is_unavailable_and_spawns_nothing` | 0.15 s                                                                            | 0.08 s                                       | 0.08 s                                  | none                          |
| `probe_verify_refused_spawns_nothing`              | 0.11 s                                                                            | 0.09 s                                       | 0.05 s                                  | none                          |
| slowest others                                     | `otp_tests::hostile_labels_filtered` 49.6 s, `empty_label_prompts_refused` 44.6 s | `otp_tests::second_prompt_unexpected` 23.6 s | `suspend::suspend_ends_by_stage` 20.5 s | none                          |

- Failing tests: none in 3 runs, so there is no failure message to record. 031 r3 N1's three failures did not reproduce. A copy-check cause for them is **unconfirmed** (plan:9).
- `each_failure_line_sets_the_exit_reason` is **confirmed** load-sensitive on `dev`: 95–113 s of its 120 s budget. On this branch at load 45–56 it took 3.5–10.0 s (round 1).
- No failure points to a cause this branch leaves unfixed, so no full round is needed.

### Claims list

| line                                                         | cleared by                                |
| ------------------------------------------------------------ | ----------------------------------------- |
| plan:9 "Unconfirmed … had no failure"                        | runs 1–3 above                            |
| plan:10 "Confirmed load-sensitive … 112.6 s, 95.0 s, 97.3 s" | runs 1–3 above                            |
| plan Known limit 4                                           | round 1 _Not run_; this round's _Not run_ |
