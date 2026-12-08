verdict: PASS
mode: normal
pass_sha: 84ccf8f62cb8fd7521b7b4ed1663ab69470cc5a1

# 047 — review round 2 (normal)

Run level quick: full gate not run, by policy; no test-related, preflight or baseline (spawn rule). Round 2 blocking list applied (`reviewer-rare.md` → _Round 2 and later_).

## 4.0 (app)

- reuse: no
- reason: no report: .test-evidence.json is missing (condition 1)
- retried: (none)

## New tests (4.1)

- `node --test` oss-files, readme, coverage-merge-check, release-workflow, app-test, third-party-notices: 502/502 pass.
- `workflow-lint.mjs .github/workflows`: `3 files ok`; `actionlint`: 0; `make security`: all scanners passed; `claims-scan`: 0.
- 4.2 test-related: not run (run: quick).

## Re-check of security r1 F1 (release-cache integrity)

Fixed. check.yml `on` = {workflow_dispatch, pull_request, push: branches [dev]}; push with only `branches` does not fire on tags. Both jobs carry CHECK_IF, so a dispatch on `main` or a tag skips both jobs. A tag run of release.yml restores from its own ref and main only; dev, task/ branches and PR merge refs are not readable there. The job `if` goes past the literal ruling (a), and is needed: without it the kept `workflow_dispatch` on main would run both jobs in main's scope. Accepted. The lint holds both rules by parsed deep-equal / exact string, fail closed (probes below). The narrowed claims (workflow-lint header, check.yml header, plan G1 line, docs/release.md, app.md, CONTRIBUTING) match what the lint proves. Remaining sibling: brew-drift.yml (schedule on main) runs only checked-in `brew-lock.mjs --drift`, with no downloaded code. Known limit 9 covers it.

## Findings

None blocking.

## Probes (G1 lint: temp workflows dir, release.yml + brew-drift.yml copied, check.yml varied)

| shape | result |
| --- | --- |
| baseline | exit 0 |
| push [dev, main] / ["**"] / [dev, "ma*"] | refused (on.push.branches[n]) |
| push branches-ignore / tags added / no filter / branches string / paths added | refused |
| `on` list form / string `push` | refused |
| schedule added / dispatch with inputs | refused |
| duplicate unquoted `on:` (Psych key `true`) with push main | refused (unknown top-level key) |
| app if removed / `|| true` / `${{ }}`-wrapped / dev→main / `always()` / trailing space | refused |
| coverage if removed / `startsWith(github.ref,'refs/heads/')` | refused (COVERAGE diff) |
| new job without if | refused |
| new job with exactly CHECK_IF | passes (intended: same refs) |

coverage-merge-check (N1):

| shape | result |
| --- | --- |
| empty / one exact partial / CRLF partial / ANSI-coloured partial / OSC-hyperlinked partial | ok |
| `Warning:` capitalised / indented / tab after colon | refused |
| `warning: 3 functions have mismatched data` / `error:` / `ERROR :` | refused |
| `.profdata` warning / `note:` naming a `.profraw` | refused |
| benign `(0 errors)` mid-line / cargo `Finished` line | ok |
| real run 47981587774 a1 coverage job (script at 810a147f) | green, no `coverage:` refusal |

Perf flake (asked by orchestrator):

| evidence | result |
| --- | --- |
| app job runs of `perf_idle_debug_agent_cpu_within_budget` since the 30 s settle (a0d94165): f8b01918, fa508701, d56a5ab4, 810a147f a1, 810a147f a2 | pass, pass, pass, FAIL (CPU mean 0.60 %, max 1.50 %, 3-sample window), pass |
| rerun alone locally (`make x CMD="cargo nextest run -p agent --test perf_check perf_idle_debug_agent_cpu_within_budget"`) | PASS (40.7 s) |

## Notes (non-blocking)

- N1 defer (new follow-up Bug task, e.g. "perf_idle_debug_agent_cpu_within_budget still load-sensitive on the GitHub runner"): with the 30 s settle the test failed 1 in 5 app-job runs on the GitHub runner (0.60 % vs 0.50 %, max sample 1.50 %, so this is partly live CPU, not only `ps` decay). It passed alone and on the rerun. It is load-sensitive, not a race, so under AGENT-RULES → _Known flakes_ it is a flake, not a finding. One green rerun shows the KF-021 acceptance was met once. It does not show the fix holds. The test is still flaky: a 3-sample window under full-suite load is noisy. The orchestrator should file the follow-up and add a known-failures (flake) row, since this task deleted the row. A fix could be a longer window, or running the test serially (nextest test-group), without raising the budget. Round 1 had no data on this.
- N2 accept: the job `if` beyond ruling (a) is right and needed (see F1 re-check). A dispatch on another ref shows skipped jobs (Known limit 11).

## Commands run

| command | exit |
| --- | --- |
| `git fetch origin && git pull --ff-only` | 0 |
| `git diff origin/dev...HEAD --stat`; `git diff 233e78ae..810a147f` | 0 |
| `node scripts/test-evidence.mjs check --app app --task-doc …047-open-source-readiness.md` | 1 (reuse: no) |
| `node --test scripts/tests/{oss-files,readme,coverage-merge-check,release-workflow,app-test,third-party-notices}.test.mjs` | 0 (502/502) |
| `node scripts/release/workflow-lint.mjs .github/workflows` | 0 |
| `actionlint .github/workflows/*.yml` | 0 |
| `node /tmp/rev047r2/probe.mjs <repo>` (lint, 24 shapes) | 0 |
| `node /tmp/rev047r2/cov.mjs <script>` (15 shapes) | 0 |
| `gh run list --workflow check.yml --branch task/047-open-source-readiness`; `gh run view … --log / --log-failed` (runs 47981587774 a1/a2, 47901890407, 47893025850, 47879740155) | 0 |
| `make x CMD="cargo nextest run -p agent --test perf_check perf_idle_debug_agent_cpu_within_budget --no-capture"` | 0 |
| `node scripts/claims-scan.mjs` | 0 |
| `make security` | 0 |
