# 047 — implementer round 2 (fix: security F1 ruling (a), N1, sec N2)

run: quick · risk: normal · mode: fix · size: full · reviews: `047-log-rev-r1-sec.md` (FAIL, F1), `047-log-rev-r1.md` (PASS, notes) · plan: `047-log-plan.md` → _Fix round 2_

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `node --test scripts/tests/coverage-merge-check.test.mjs` | 0 (33/33) | 233e78ae + uncommitted |
| `node --test scripts/tests/release-workflow.test.mjs` | 0 (374/374) | 233e78ae + uncommitted |
| `make x CMD="node --test scripts/tests/oss-files.test.mjs scripts/tests/readme.test.mjs scripts/tests/coverage-merge-check.test.mjs scripts/tests/release-workflow.test.mjs scripts/tests/app-test.test.mjs"` | 0 (493/493) | 233e78ae + uncommitted (= 810a147f) |
| `node scripts/release/workflow-lint.mjs .github/workflows` | 0 (`3 files ok`) | 810a147f |
| red probe: round 1 lint (`git show HEAD:…workflow-lint.mjs`) on check.yml with `[dev, main]` and no job `if` / round 2 lint on the same | 0 / 1 (`on.push.branches[1]`, `jobs.app.if`, `jobs.coverage.if`) | 233e78ae |
| red probe: round 1 `check()` on `.profdata` warning, `error:`, indented warning, `.profraw` in a note line | ok true for all four (round 2: refused, N1 rows) | 233e78ae |
| `actionlint .github/workflows/*.yml` | 0 | 810a147f |
| `lychee --offline README.md CONTRIBUTING.md docs/release.md` | 0 (0 errors) | 810a147f |
| `node scripts/claims-scan.mjs` | 0 (271 lines; new ones cleared in Notes) | 810a147f |
| `node scripts/merge-recheck.mjs --pre-review` | 0 `continue` (origin/dev not moved) | 233e78ae |
| `gh workflow run check.yml --ref task/047-open-source-readiness` → run 47981587774 (headSha 810a147faaa8a936ca9805f32ff50f728eb16360 = pushed HEAD); `gh run watch --exit-status` | attempt 1: 1 — `app` failure at `make check`: `perf_idle_debug_agent_cpu_within_budget` CPU mean 0.60 % (budget ≤ 0.50 %), 2424/2425; `coverage` success | 810a147f |
| `gh run rerun 47981587774 --failed`; `gh run watch --exit-status`; `gh run view --json jobs`; `gh run view --log` | attempt 2: 0 — run `success`; `app` success (`security: all scanners passed`, 2425/2425); `coverage` success (attempt 1 job: `2425 tests run: 2425 passed`, `Finished report saved to lcov.info`, merge check printed no `coverage:` line, upload step `success`, Codecov "Token required - not valid tokenless upload" logged as error-level text, step green, `fail_ci_if_error: false`) | 810a147f |

Files edited: `.github/workflows/check.yml`, `scripts/release/workflow-lint.mjs`, `scripts/coverage-merge-check.mjs`, `scripts/tests/{release-workflow,coverage-merge-check,readme}.test.mjs`, `README.md`, `CONTRIBUTING.md`, `docs/release.md`, `docs/01-technical-specs/07-coding-standards/app.md`, `047-log-plan.md`.

## Not run

| what | why |
| --- | --- |
| final writing run (`make test`), preflight, test-related, local `make check` | run level quick (spawn rule); the dispatched `app` job ran `make check` green at 810a147f; this round changed no Rust |
| an accepted Codecov upload | Global Upload Token setting (Known limit 8, human) |
| a real dispatch on `main` showing both jobs skipped | needs check.yml on main; CHECK_IF covered by the lint rows; QA |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| sec F1 | unpinned run-time code in a job sharing the release build's cache scope | check.yml triggers (push main, glob, `**`, no filter, branches-ignore, tags, tags-ignore, paths, schedule, merge_group, list/string `on`, missing, unquoted); `workflow_dispatch` on main or a tag (job `if`); check.yml jobs `app`, `coverage`, a new job; `brew-drift.yml` (schedule on main, DRIFT: checkout + `brew-lock.mjs --drift` only); any new non-release workflow file (OTHER_TRIGGERS allows push to main) | triggers: `TRIGGER_REFUSED` (22 rows); job if: `IF_REFUSED` (16 rows incl. test-defined job `extra`) + allowed row; brew-drift: no downloaded code (Known limit 9); new files: Known limit 9 |
| sec F1 (claim) | a doc sentence wider than the lint proves | `workflow-lint.mjs` header, `release-workflow.test.mjs:428` comment, `docs/release.md` verify row, plan G1 threat line, app.md line 194, check.yml header | all narrowed to "no step declares a cache action; run-step commands not checked; check.yml never on main or a tag" |
| N1 | a parser of tool output whose default branch passes an unparsed line | `coverage-merge-check.mjs` `classify`; `flags_of` (first-match, reviewed r1); `third-party-notices.mjs` bundled-licences rows (our own file, malformed row throws) | `DIAGNOSTIC_ROWS` (17 rows) + `cleanLine` / `classify` rows |
| badge `branch=main` | a CI-status reference to main after main lost its run | README CI badge, README coverage badge (Codecov default branch = main gets no upload), readme `BADGES`, MSRV badge (reads Cargo.toml, not CI: unchanged) | CI `branch=dev`, coverage `/dev`; readme badge test |

## Notes

| item | detail |
| --- | --- |
| beyond the literal ruling | every check.yml job has `if: CHECK_IF` (`github.event_name == 'pull_request' \|\| github.ref == 'refs/heads/dev' \|\| startsWith(github.ref, 'refs/heads/task/')`): the kept `workflow_dispatch` on `main` (or a tag) would otherwise run both jobs in that cache scope. A dispatch on any other ref shows as skipped (Known limit 11). |
| coverage badge | also moved to `dev` (`codecov/c/github/ofsazib/openconnect-ui/dev`); without it the badge would read main, which gets no upload |
| flake | attempt 1 `app` failed `perf_idle_debug_agent_cpu_within_budget` at 0.60 % CPU (KF-021b test, load-dependent `ps %cpu`); rerun once green. Not a race. The orchestrator may want a known-failures row if it recurs |
| default branches (Guards rule 5) | `workflow-lint.mjs` `checkOther`: `if (d) say(… CHECK_ON …)` (any `firstDiff`), job `if`: `!(isMap(job) && job.if === CHECK_IF)` → refuse, tested with test-defined job `extra`; `coverage-merge-check.mjs` `classify`: `else if (DIAGNOSTIC.test(line)) unparsed.push(line)` → `ok = false` |
| hostile-reviewer top 3 | (1) dispatch on main bypasses the trigger rule → closed by CHECK_IF, rows; (2) `branches-ignore`/glob reaching main → CHECK_ON deep-equal, rows; (3) a real llvm-cov `warning:` line (e.g. "functions have mismatched data") now fails the job → intended per ruling (refused row); run 47981587774's report stderr had none |
| task doc AC 5 (for the orchestrator to paste) | `- CI: the coverage job runs on PRs and pushes to \`dev\` (never on a push to \`main\`, and a hand-started run on any ref but \`dev\` or a \`task/\` branch skips it, so no check.yml job runs in \`main\`'s or a tag's cache scope; security F1 ruling (a)), uploads lcov, and its failure does not fail \`make check\`.` |
| task doc, other lines to align | §2 line 53 `(pull_request, push to dev/main;` → `(pull_request, push to dev; never main;`; §8 line 137 and the Known-limits bullet `uploads from dev/main and same-repo branches` → `uploads from dev and same-repo branches` |
| task doc §8 Known limits text (sec N2) | `- Known limits (round 2): scripts/release/workflow-lint.mjs parses YAML with Ruby's Psych, which keeps the last of duplicate mapping keys, so a workflow file with a duplicate key is checked as its last value; GitHub rejects such a file and does not run it (not verified on GitHub). G1's trigger and job-if rules (CHECK_ON, CHECK_IF) hold for check.yml only: another workflow file outside release.yml may still run on main with actions/checkout and run steps, whose commands are not checked. A hand-started check.yml run on a ref other than dev or a task/ branch shows both jobs as skipped.` |

| claims line | cleared by |
| --- | --- |
| `workflow-lint.mjs:52-63` header (no cache action declared; run steps not checked; CHECK_ON; CHECK_IF; check.yml never on main or a tag; other files may) | TRIGGER_REFUSED, IF_REFUSED, F1 rows; Known limit 9 |
| `check.yml:3-7` header | real-file rows `check.yml triggers are … dev only`, `every real check.yml job has exactly CHECK_IF`; run 47981587774 jobs ran on the task branch |
| `coverage-merge-check.mjs:5-9` header (cleaning, diagnostic forms, exact WARNING) | DIAGNOSTIC_ROWS, `cleanLine`, `classify` rows |
| `CONTRIBUTING.md:64-66,72-73,76-77` (dev only, badges show dev, warning/error lines fail, uploads from dev) | readme badge test, trigger rows, N1 rows |
| `docs/release.md:86` verify row | F1, COVERAGE, TRIGGER_REFUSED, IF_REFUSED rows |
| `app.md:194` workflow-lint clause | same rows |
| `release-workflow.test.mjs:428-429` comment | F1 rows; G1 round 2 tables |
