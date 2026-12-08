# 049 — implementation log, round 1

run: quick · risk: high · mode: build

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `node --test scripts/tests/release-workflow.test.mjs` (new 049 rows against the old lint, red check) | 1 (65 of 74 fail) | 7e1eecd8 + uncommitted (old lint swapped in) |
| `node --test scripts/tests/ci-tools.test.mjs` (red, before the script) | 1 (22 fail) | 7e1eecd8 parent + uncommitted |
| `node --test --test-name-pattern=host-tools scripts/tests/app-make.test.mjs` (red, before the split) | 1 (3 fail) | 58545c67 + uncommitted |
| `node --test scripts/tests/release-tag.test.mjs` (red, before tag-check) | 1 | 7e1eecd8 + uncommitted |
| `node --test --test-name-pattern="real workspaces\|AC 5" scripts/tests/release-bump.test.mjs` (old bump-version swapped in, red) | 1 (6 fail) | 019c745b parent + uncommitted |
| `node scripts/release/workflow-lint.mjs .github/workflows` | 0 (`3 files ok`) | 0af8fbb8 |
| `node --test` release-workflow, ci-tools, app-make, release-tag, release-bump, readme, oss-files | 0 (686 pass) | 0af8fbb8 |
| `make security-db && make security` | 0 (`all scanners passed`) | 0af8fbb8 |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`) | 0af8fbb8 |
| `node scripts/claims-scan.mjs` | 0 (111 lines, Notes) | 0af8fbb8 |
| `gh workflow run check.yml --ref task/049-…` → run 48107908332 | app: failure (in-task, fixed in aa75e591); coverage: cancelled by GitHub (never acquired a runner) | 0af8fbb8 |
| `gh workflow run release.yml --ref task/049-…` → run 48107914613 | verify success; build arm64 cancelled by GitHub (never acquired a runner); build x86_64 see Notes | 0af8fbb8 |
| `node --test scripts/tests/ci-tools.test.mjs scripts/tests/app-related.test.mjs` | 0 (46 pass) | aa75e591 + uncommitted |
| `node --test` app-security, it-script, it-workspace, release-brew-lock, release-brew-cache, release-fetch, release-brew, app-related, app-make | 0 (525 pass) | aa75e591 |

Files edited: `.github/workflows/{brew-drift,check,release}.yml`, `CONTRIBUTING.md`, `Makefile`, `docs/01-technical-specs/07-coding-standards/app.md`, `docs/release.md`, `docs/user-guide.md`, `scripts/bump-version.sh`, `scripts/ci-tools.mjs` (new), `scripts/release/{bump-version,tag-check,workflow-lint}.mjs`, `scripts/tests/{app-make,ci-tools (new),release-bump,release-tag,release-workflow}.test.mjs`, `tools.versions`.

## Not run

| what | why |
| --- | --- |
| `make test` (final writing run), `make check`, `make lint` / `typecheck` | run level quick (no Rust code changed; the run-level hook blocks `make check`) |
| Second `check.yml` dispatch after aa75e591 | orchestrator ruling: one dispatch only |
| R6 cold time of `coverage` | GitHub never assigned a macOS arm64 runner (annotation "The job was not acquired by Runner of type hosted even after multiple attempts"; "capacity constraints … macOS arm64") |
| Release dry run `dry-cask` / `dry-install-test` | `build (arm64)` not acquired by a runner (same capacity annotation), so the jobs that need it did not run |
| AC 1 warm times | post-merge only (R9, N1) |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| CI run 48107908332: `import without process.argv[1]: ci-tools.mjs` failed (the module ran main on import) | script runs main on import | `scripts/tests/app-related.test.mjs` loops over every `scripts/*.mjs`; `scripts/release/*.mjs` are not in that loop (unchanged, out of scope) | ci-tools.mjs guarded by `import.meta.url === pathToFileURL(process.argv[1])` (aa75e591); the loop test is the regression test |
| bump-version on the real workspace: `spawnSync cargo ENOBUFS` (full `cargo metadata` > 1 MiB) | child-process output above the default buffer | `grep -rn "maxBuffer\|'metadata'" scripts`: app-related.mjs, third-party-notices.mjs, brew-*.mjs set one; tag-check.mjs and bump-version's `--no-deps` calls are small | `maxBuffer` 256 MiB in bump-version.mjs; test `the real workspaces bump to the next patch…` (git archive of HEAD) |
| a guard pinning only "40 hex" | allowed action at any commit | every `uses` check in workflow-lint (release steps, checkOther, DRIFT, COVERAGE, APP) | `PINS` / `pinnedOf` in all three; WF 049 G1 rows per file |
| PR-reachable cache save | cache action outside release `build` | check.yml APP / COVERAGE (exact `save-if`), third check.yml job, other.yml, release jobs other than build | WF 049 G3 save-if rows ×4 per job, F1 rows (extra job), existing CACHE_STEPS rows |

## Notes

| item | detail |
| --- | --- |
| R6 outcome | `app`: outcome (d) — failed after 26 min 24 s (job 16:40:58–17:07:22; tools 1 min, `make check` 25 min 10 s) at the node script tests, an in-task cause (ci-tools.mjs import), fixed in aa75e591; nextest had passed (2430 tests, 727.8 s). The failure came at the end of `make test`, so a cold `app` run is about 26–27 min (≤ 46 min), not yet measured green. `coverage`: no runner (GitHub capacity), no measurement. → `result: partial`; a second dispatch (or the PR's own run) gives the numbers |
| Node 20 annotations | none on the completed jobs: check `app` (147624605019), release `verify` (147624629793); the only annotations are GitHub's capacity notice and the failures above. x86_64 build of 48107914613 still running at log time (Homebrew source build, `untrusted` key class) |
| install-action | taiki-e step 2 s (cargo-nextest, cargo-llvm-cov, cargo-audit, cargo-deny), `host-tools-ci` 58 s, rust-cache restore 2 s (cold: no `dev` cache) — the old `make host-tools` took 12–15 min |
| Deviation | `DISPATCH_IF` stays a key of `IF_EVENTS` (plan said removed): no job uses it; it keeps the 034.04 test rows that move publish/cask/tap onto a dispatch-only `if` meaningful. A closed entry reaching only `workflow_dispatch` |
| Deviation | `app`'s checkout gains `persist-credentials: false` (APP holds it; G3 row `app: persist-credentials removed`) |
| Docs, Timings table | the docs/release.md Timings row for task 049 (Doc fixes) is not added: the dry run did not complete both builds |
| Claims list | `scripts/release/workflow-lint.mjs:16-17` "every `uses` … at the commit PINS lists … any other commit is refused" — cleared by WF `049 G1` rows (release.yml, check.yml, brew-drift.yml, other.yml) |
| Claims list | `workflow-lint.mjs:23` reach / TAG_ONLY / NO_PUBLISH sentence — cleared by WF `049 G2` rows and `W2 / task 049 R1` |
| Claims list | `workflow-lint.mjs:57-64` APP / COVERAGE exceptions — cleared by WF `049 G3` rows and `G3: the real check.yml …` |
| Claims list | `workflow-lint.mjs:145` PINS runtime sentence — Known limit 1 (checked once with `gh api`, plan R7) |
| Claims list | `workflow-lint.mjs:206, 215, 225, 244` constant docstrings — deep-equal of the constants (G3 rows) |
| Claims list | `workflow-lint.mjs:630` every check.yml job carries CHECK_IF — existing G1 job-if rows |
| Claims list | `scripts/ci-tools.mjs:10-15` line grammar and exits — CT rows (exit 1 per line kind, exit 2 usage) |
| Claims list | `scripts/release/bump-version.mjs:15-17` checks and restore — BV AC 5 rows (restore byte-equal, missing it files) |
| Claims list | `scripts/release/tag-check.mjs:23-25` schedule only on main, other events exit 2 — TG G5 rows and the event loop |
| Claims list | `docs/release.md:53` main run install-tests both zips before any tag — WF `W2 / task 049 R1` (push-main reach); first live run on main is Known limit 10 |
| Claims list | `docs/release.md:93, 99` verify / dry-cask rows — WF G1/G3/R1 rows, TG G5 |
| Claims list | `docs/release.md:167` schedule disabled after 60 days, runs only from main — Known limit 4 (GitHub's rule, written where claimed) |
| Claims list | test-file comments (release-bump 304-305, release-tag 298-299, release-workflow 243, 723, 774) — describe the tests they head |
| Claims list | the remaining lines are in `049-log-*` review / plan logs (not code or docs) |
| For the orchestrator | Coverage and arm64 jobs need a re-run when GitHub's macOS arm64 capacity returns (one more `check.yml` dispatch, or the PR's own run, which is also cold) |
