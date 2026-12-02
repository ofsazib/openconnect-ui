# 044 — development plan

Bug, risk low, run quick. Files: `.config/nextest.toml`, `crates/test-support/src/budget.rs`,
`docs/01-technical-specs/07-coding-standards/app.md` (layout line).

## Architecture & Design

- repro (alone, at quick the full gate is never run): each test run alone through
  `make x CMD="cargo nextest run -p <crate> --all-features --locked --test <bin> -E 'test(=<name>)'"`, SHA 5a3fde4:

| test                                                                                     | alone (measured) | why slow (read + probe)                                                                                                                              |
| ---------------------------------------------------------------------------------------- | ---------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| `agent::release_check check_release_item_15`                                             | 45.96 s          | one fixture `.app` edit (`codesign`, `install_name_tool`, `cc`) and one full `check-release.sh` run per row                                          |
| `agent::release_check check_release_refuses_a_release_helper_without_a_matching_team_id` | 30.37 s          | one `sign.sh` stub run, then one `check-release.sh` run per row                                                                                      |
| `helper::install_script socket_dir_shapes_on_install_and_uninstall`                      | 43.47 s          | 36 install/uninstall script runs on 4 worker threads of its own                                                                                      |
| `helper::openconnect_bundle bundle_openconnect_dylib_cap`                                | 62.82 s          | 499 `install_name_tool` runs (probe: ~10 ms each, ~5 s), one `cc` link of 253 dylibs and two `bundle-openconnect.sh` runs over 253 dylibs (the rest) |
| `agent::perf_check perf_needs_a_gui_session`                                             | 13.72 s          | 14 `app-perf.sh` runs, each with new fakes (first-exec scan of each new script)                                                                      |

- root cause: `.config/nextest.toml:3` — one 120 s budget (30 s × 4) for every test; these five take 14–63 s alone and, under `make check` (llvm-cov instrumented, all test threads busy), more than 120 s, so nextest kills them.
- dropped hypotheses: none tried beyond the measured cost above (the cost is the script runs the assertions are about).
- Cost cuts: none. Each test's time is in the script runs its rows assert (one run per row); fewer runs or smaller inputs change what is asserted (Out of Scope). The dylib cap needs 253/254 dylibs by definition (T67).
- Change: one `[[profile.default.overrides]]` per test, `filter = "binary_id(<bin>) & test(=<name>)"`, `slow-timeout = { period = "60s", terminate-after = 5 }` (300 s, about 5× the slowest alone time), each with a reason comment. `socket_dir_shapes_on_install_and_uninstall` also gets `threads-required = 4` (it runs 4 worker threads of its own). Global `slow-timeout` unchanged.
- Guard: a parsed check of `.config/nextest.toml` in `crates/test-support/src/budget.rs` tests (it already parses the file with `toml`).

## Guards

| guard                                      | mechanism                                 | invariant                                                                                                                                                                                                                                                                     | threat                                                                        | closed allow-list                              |
| ------------------------------------------ | ----------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------- | ---------------------------------------------- |
| `slow_overrides(doc)` in `budget.rs` tests | parses `.config/nextest.toml` with `toml` | every `profile.default.overrides` entry with a `slow-timeout` has it as a table with `period = "<n>s"` (n ≥ 1) and an integer `terminate-after` ≥ 1, and its `filter` is in the allow-list; any other shape (string shorthand, no `terminate-after`, unlisted filter) → `Err` | a hung test under an override never killed; an override widened to more tests | the five `binary_id(...) & test(=...)` filters |

## Test Table

| source                                | test                                                                                                                                                                                                                                                                                             | status                                                                                             |
| ------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------- |
| repro                                 | the five tests alone (times above)                                                                                                                                                                                                                                                               | pass (5a3fde4)                                                                                     |
| AC 1 / §13 line 1 (three full gates)  | human: `/run-full-gate` × 3                                                                                                                                                                                                                                                                      | N/A — quick run never runs `check`; human-run (§11)                                                |
| AC 2 (global unchanged)               | `per_test_matches_nextest_config` (30 s × 4 = 120 s) + `bounds`                                                                                                                                                                                                                                  | pass (d3d6b04)                                                                                     |
| AC 2 (per test, closed list)          | `slow_overrides_are_the_five_bounded_ones`: real file → `Ok`, filter set == the five, each 60 s × 5                                                                                                                                                                                              | pass (d3d6b04); red with `slow-timeout = "60s"` planted (panicked at budget.rs:320)                |
| AC 3 / §13 line 2 (hang still killed) | `slow_overrides_refuse_an_unbounded_or_unlisted_shape`: constructed docs — string `slow-timeout = "60s"`, no `terminate-after`, `terminate-after = 0` or a string, period `"1m"` / `"0s"` / missing, an extra key, an unlisted / widened / missing filter, `overrides` not an array → each `Err` | pass (d3d6b04)                                                                                     |
| AC 3 probe                            | `perf_needs_a_gui_session` made to hang (temporary edit, not committed) under the real override → nextest `TIMEOUT` at 300 s                                                                                                                                                                     | pass (d3d6b04 + uncommitted probe edit, reverted): SLOW at 60/120/180/240 s, `TIMEOUT [ 300.014s]` |
| §8 shared CPU                         | budget 300 s ≈ 5× slowest alone (63 s)                                                                                                                                                                                                                                                           | N/A — not measurable in a quick run; Known limits                                                  |
| §9b `binary(tray_quit)` kept          | `slow_overrides_are_the_five_bounded_ones` finds `binary(tray_quit)`, asserts no `slow-timeout`; `slow_overrides_refuse_…` `no_slow` row                                                                                                                                                         | pass (d3d6b04)                                                                                     |
| §13 line 3                            | —                                                                                                                                                                                                                                                                                                | N/A — risk low (doc)                                                                               |

## Threat & Probe Matrix

| probe                              | expect                                                                                               |
| ---------------------------------- | ---------------------------------------------------------------------------------------------------- |
| filter typo (no test matches)      | override silently unused; check: each filter run with `cargo nextest list -E` matches exactly 1 test |
| hang under override                | killed at 300 s (probe above)                                                                        |
| `tray_quit` override still applies | `cargo nextest show-config test-groups` N/A; read diff                                               |

## Siblings

| sibling                                                                | same effect         | covered?       | test row or known limit |
| ---------------------------------------------------------------------- | ------------------- | -------------- | ----------------------- |
| `binary(tray_quit)` override                                           | per-binary override | yes, unchanged | §9b row                 |
| other tests near 120 s under load (e.g. `release_chain_runs_in_order`) | same budget         | no             | Known limits            |

## Outbound order

N/A — test configuration, no outbound calls.

## Known limits

- A much slower machine, or more parallel worktrees, may need a larger budget (task §8).
- Other tests that pass alone in under 30 s but near 120 s under a loaded gate are not overridden (only the five measured offenders).

## Doc fixes

| file:line                                               | old                               | new                                                                                                                        |
| ------------------------------------------------------- | --------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| `docs/01-technical-specs/07-coding-standards/app.md:46` | `nextest profile (JUnit output)`  | `nextest profile (JUnit output; per-test overrides: tray_quit runs alone, five heavy script tests get 60 s × 5, task 044)` |
| `crates/test-support/src/budget.rs:35`                  | `The time nextest gives one test` | `The time nextest gives one test without its own override`                                                                 |

## Step-by-Step Instructions

1. `.config/nextest.toml`: append five overrides (comment per test: name, alone time, reason).
2. `crates/test-support/src/budget.rs` tests: `fn slow_overrides(doc: &toml::Table) -> Result<Vec<String>, String>`, the allow-list const, the two tests above; `PER_TEST` docstring fix.
3. `app.md:46` fix.
4. Run: `make x CMD="cargo fmt --all --check && cargo clippy -p ocui-test-support --all-targets --all-features --locked -- -D warnings && cargo nextest run -p ocui-test-support --all-features --locked"`; `cargo nextest list -E <each filter>`; the hang probe; `make security`.

## Self-review

| item           | result         | evidence                                                                                                                                                                                |
| -------------- | -------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1 Guards       | pass           | one guard; default branch `Err` for any non-table / missing / unlisted shape; refusal tested with constructed docs                                                                      |
| 2 Kinds        | pass           | slow-timeout kinds: table with `<n>s` + int ≥ 1 → ok; string, other table shapes → `Err`                                                                                                |
| 3 Locks        | N/A — no locks |                                                                                                                                                                                         |
| 4 Tests        | pass           | every AC / §8 / §9b / §13 line has a row                                                                                                                                                |
| 5 Known limits | pass           | slower machine, un-overridden near-limit tests                                                                                                                                          |
| 6 Siblings     | pass           | `grep -rn "overrides\|threads-required" .config` → only `tray_quit`                                                                                                                     |
| 7 Doc fixes    | pass           | `grep -rn "120 s\|terminate-after\|slow-timeout\|nextest kills"` over docs, crates, scripts: `budget.rs:35`, `app.md:46`; `release_check.rs:1189` stays true (no override on that test) |
| 8 Outbound     | N/A            |                                                                                                                                                                                         |
| 9 Stale text   | pass           |                                                                                                                                                                                         |
