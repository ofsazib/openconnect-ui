# 049 — review, round 1

verdict: FAIL
mode: normal
pass_sha: 209c68d7b43fcfb3f5c249c2c5877e950f7b6777

run: quick · risk: high · security_sensitive: true. The full gate was not run, by policy. `test-related` was not run either: the run level is quick and the orchestrator ruled it out. The review covers the diff through the new and changed node tests, the probes and the CI runs.

## 4.0 reuse (app)

reuse: no
reason: no report: .test-evidence.json is missing (condition 1). A security_sensitive task gets no reuse anyway.
retried: (none)

## New tests (4.1) and 4.2

- `node --test` on release-workflow, ci-tools, app-make, release-tag, release-bump and app-related: 633 of 633 passed, 0 skipped. The real-workspace bump test ran; it was not skipped.
- readme, oss-files and release-brew-cache: 153 of 153 passed.
- `node scripts/release/workflow-lint.mjs .github/workflows`: exit 0, "3 files ok".
- `make security`: exit 0, "all scanners passed".
- 4.2 `test-related`: not run. The run level is quick and the orchestrator said not to run it. No JS lint target exists in the Makefile, so lint on the touched `.mjs` files is N/A.

## CI evidence (read-only; nothing dispatched)

| Row                                          | Run / job                                                                                          | Result                                                                                                                                                                                                          |
| -------------------------------------------- | -------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| R6 `app`, cold (run 48115929124 at 209c68d7) | job 147653207981                                                                                   | success. Job time 28 min 45 s (17:14:54–17:43:39); `make check` took 27 min 17 s; tools step + install-action + `host-tools-ci` took about 1 min 15 s. Outcome **(a)**: 28.75 ≤ 46 min                          |
| R6 `coverage`, cold (same run)               | job 147653207913                                                                                   | **failure** after 15 min 25 s. nextest result: 2430 run, 2429 passed, 1 TIMEOUT (`helper::vpnc_wrapper refused_dns_env_never_runs_vpnc_script` at 120.015 s). Outcome **(d)** (finding F3)                      |
| AC 3, check run                              | annotations of both jobs (run 48115929124) and of app and verify in runs 48107908332 / 48107914613 | No "Node.js 20" annotation. The only annotations are GitHub's arm64 capacity notice and the failures. Checked in the logs too: `grep -ci "node.js 20"` = 0 for both jobs                                        |
| AC 3, release dry run                        | run 48107914613                                                                                    | **open.** verify passed with no Node 20 annotation. build arm64 was cancelled because no runner was assigned. build x86_64 was still in progress at 17:44 UTC. dry-cask, dry-install-test and scan have not run |
| Cache scope                                  | app log                                                                                            | `save-if: false` and "No cache found." on the task branch, so the task branch neither saved nor restored a cache, as R9 says                                                                                    |
| Tool install                                 | both logs                                                                                          | `INPUT_TOOL` equals the ci-tools.mjs list for each job. Each tool installed from its prebuilt binary in about 1 s                                                                                               |
| AC 1 warm                                    | —                                                                                                  | open until after merge (N1, as accepted)                                                                                                                                                                        |

## Findings (most severe first)

### F1 — fail-open default: `scripts/ci-tools.mjs:75` runs nothing, with exit 0, when it is started through a symlinked path

- **What's wrong:** the main guard is `import.meta.url === pathToFileURL(process.argv[1] ?? '').href`. `import.meta.url` is the resolved real path, but `argv[1]` is the path as typed. When the two differ, `main` never runs and the process exits 0 with no output, for any arguments, an unknown job included. That breaks G4's default ("Unknown job → exit 2") and the header claim at lines 15 and 74 ("Exit: 0 printed; … 2 usage", "Runs only as a script").
- **Why it matters:** in a job, an empty `steps.tools.outputs.tools` makes taiki-e/install-action exit 0 with only a "no tool specified" warning (main.sh:505-510 at ba5e746). Then `scripts/app-test.sh:66-68` falls back to `cargo test` when nextest is missing. That is the silent fallback §8 forbids.
- **Reach today:** the CI path is not affected. GitHub's workspace is not a symlink, and run 48115929124 printed the list. This is a security_sensitive guard, though, and a probe bypasses it.
- **Fixed:** compare real paths, as `scripts/merge-recheck.mjs:328` does (`realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))`). Add CT tests that run the script through a symlinked dir and through a symlinked file: each must print the list, and an unknown job must exit 2. The import test must stay green.
- **Class:** an "am I the main module" check that compares an unresolved path with a resolved one. The same pattern appears in codemap.mjs, claims-scan.mjs, test-evidence.mjs, stale-paths.mjs and write-test-evidence.mjs. Those are outside this task; only ci-tools.mjs feeds a guard.

| shape                                                | result                                         |
| ---------------------------------------------------- | ---------------------------------------------- |
| `node scripts/ci-tools.mjs coverage` (relative)      | prints the list                                |
| absolute path                                        | prints the list                                |
| `…/scripts/../scripts/ci-tools.mjs`                  | prints the list                                |
| symlinked file `/tmp/…/ci-tools-link.mjs`            | **exit 0, nothing printed**                    |
| symlinked dir `…/scriptslink/ci-tools.mjs coverage`  | **exit 0, nothing printed**                    |
| symlinked dir with unknown job `release`             | **exit 0, nothing printed** (should be exit 2) |
| copy under `/tmp` (macOS `/tmp` → `/private/tmp`)    | **exit 0, nothing printed**                    |
| the same copy under `/private/tmp`                   | prints the list                                |
| `--preserve-symlinks-main` through the symlinked dir | exit 1 (reads tools.versions next to the link) |

needs permanent test:

```sh
ln -sfn "$PWD/scripts" /tmp/ocui-ci-tools-link
node /tmp/ocui-ci-tools-link/ci-tools.mjs app      # must print tools=…@<pins>
node /tmp/ocui-ci-tools-link/ci-tools.mjs release  # must exit 2
```

### F2 — `scripts/release/workflow-lint.mjs:412`: release.yml's `on` refusal message leaves out the schedule

- **What's wrong:** the message reads "the trigger must be exactly push of tags v* and of branch main, and workflow_dispatch (no inputs)". `ON` now also requires `schedule: [{cron: "37 4 * * 1,4"}]`. When the schedule is removed, a second cron is added or the cron is changed, the message describes the old rule, and following it removes the schedule.
- **§13 rule:** each refusal must carry "a message naming it".
- **Tests don't catch it:** the 049 G2 rows (release-workflow.test.mjs:813-815) assert only the prefix `release.yml: on: the trigger`.
- **Fixed:** the message names the Monday/Thursday schedule (exact cron). The G2 rows and the existing `pull_request` row (line 76) assert the full message.
- **Class:** a refusal message not updated when its constant changed. I checked the other changed constants: `JOBS` messages print `spec.if` / `spec.needs`, which are built from the data, and the APP / COVERAGE messages name the 049 rules. Only `ON` was missed.

| shape                      | result                              |
| -------------------------- | ----------------------------------- |
| schedule removed           | refused; message omits schedule     |
| second cron added          | refused; message omits schedule     |
| cron changed to daily      | refused; message omits schedule     |
| `workflow_run` added       | refused; message omits schedule     |
| check.yml `schedule` added | refused; message correct (CHECK_ON) |

### F3 — AC 1 (coverage, cold) not met: run 48115929124's coverage job failed on a pre-existing load-sensitive test

- **What happened:** `helper::vpnc_wrapper refused_dns_env_never_runs_vpnc_script` was killed at 120.015 s. That is the `.config/nextest.toml` default, 30 s × 4. In the same run's `app` job, the same test passed at 118.225 s, 1.8 s under the kill. The test predates this task (tasks 025/026), the diff touches no Rust code, and coverage passed on dev before (run 48026467424).
- **Load difference:** the coverage job runs `app-test.sh --lcov` with no `TEST_THREADS` cap, while `make check` sets one through check-workers.sh.
- **Why it's still a finding:** AC 1 says the coverage job passes cold inside its limit. The time is fine (about 15.5 min), but the job did not pass, and the test sits at the edge in both jobs. Under AGENT-RULES the test itself is a Bug-task matter, not a defect of this diff.
- **Fixed (orchestrator's call), either:**
  - (a) in this task: a task-044-style override for this one test (`slow-timeout = { period = "60s", terminate-after = 5 }`), with `ocui_test_support::budget`'s `slow_overrides` list updated, then one more dispatch;
  - (b) a Bug task for the test, with AC 1 coverage left open with this evidence (human decision).
- Not rerun: I can't rerun CI, and rebuilding the helper locally at run level quick was not done.

### F4 — [process] the claims list write-up is missing lines

- **What's missing:** `049-log-imp-r1.md` → Notes has no `line | cleared by` row for these lines of `node scripts/claims-scan.mjs`:
  - `.github/workflows/check.yml:12`, `:13`, `:14` and `:16`
  - `.github/workflows/release.yml:11`
  - `docs/01-technical-specs/07-coding-standards/app.md:196`
  - `scripts/ci-tools.mjs:41` and `:74`
- **What I checked:**
  - check.yml lines: cleared by the G3 rows and install-action's `fallback: none` bail.
  - release.yml:11: cleared by the G2 rows.
  - app.md:196: true.
  - ci-tools.mjs:74 is false: see F1.
- **Closes it:** add those rows (command `node scripts/claims-scan.mjs`).

## Probes (new; all passed unless marked)

| Probe                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | Result                                                                                                                  |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| Lint, G1. release.yml: checkout at v4.4.0 SHA, upper-case SHA, `@v7` tag, `./` local action, `docker://`; upload-artifact at download-artifact's SHA; taiki-e (pinned) in build; codecov (pinned) in scan                                                                                                                                                                                                                                                                                                                    | each refused, naming the step                                                                                           |
| Lint, G1. brew-drift checkout old SHA; other.yml with rust-cache pinned, checkout old SHA, reusable-workflow job `uses`; other.yml with pinned checkout (control)                                                                                                                                                                                                                                                                                                                                                            | refused ×3; control ok                                                                                                  |
| Lint, G3. third check.yml job with rust-cache, cache/save or install-action; third job with checkout + `actions: read` (control)                                                                                                                                                                                                                                                                                                                                                                                             | refused ×3; control ok                                                                                                  |
| Lint, G3, app. save-if `true`, `"true"`, `main`, `dev \|\| pull_request`; `shared-key` added; cache-bin `"true"` or bool `false`; fallback `cargo-binstall`, `skip`, `"none "`; tool literal; `checksum: false`; ci-tools job swapped; `make host-tools`; `continue-on-error`; job `permissions`; top-level `actions: write`; timeout 45; job env TAP_TOKEN; persist-credentials removed; steps swapped; `defaults.run.shell`; app renamed; duplicate `app` key (Psych keeps the last); coverage save-if removed; YAML alias | each refused                                                                                                            |
| Lint, G3, top level. check.yml: `env` and `defaults` at top level; `on` adds `main` or `schedule`                                                                                                                                                                                                                                                                                                                                                                                                                            | refused                                                                                                                 |
| Lint, G2. cask `always()`; dry-cask `!= 'pull_request'` and DISPATCH_IF only; dry-install-test with schedule; second cron, daily cron, schedule removed, `workflow_run` added                                                                                                                                                                                                                                                                                                                                                | refused (message wording: F2)                                                                                           |
| Lint, F2 tap checkout. `persist-credentials: false`; upper-case repository + persist false                                                                                                                                                                                                                                                                                                                                                                                                                                   | refused (second by the TOKEN_SITES expression rule)                                                                     |
| Lint, secrets. TAP_TOKEN in a check.yml app step env and in a release build step env                                                                                                                                                                                                                                                                                                                                                                                                                                         | refused                                                                                                                 |
| ci-tools, input. CRLF, trailing space, `00.`, `,evil@1.0.0`, space list, `-rc1`, `+x`, `v`, quoted, `export`, indented `#`, duplicate key, missing key (app), 20-digit major, Arabic-Indic digit                                                                                                                                                                                                                                                                                                                             | exit 1, each named                                                                                                      |
| ci-tools, usage and file. no job, `release`, `__proto__`; missing file                                                                                                                                                                                                                                                                                                                                                                                                                                                       | exit 2 ×3; exit 1                                                                                                       |
| ci-tools, symlink path                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | **fails open** (F1)                                                                                                     |
| tag-check verify schedule. `refs/heads/main`; `dev`, `main/`, `MAIN`, a tag, `''`; event `Schedule`, `pull_request`; push main; dispatch on a task ref (control)                                                                                                                                                                                                                                                                                                                                                             | main and controls → version; others exit 2, each named                                                                  |
| bump-version with a `crates/it/Cargo.lock` symlink                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | exit 1 "missing or not a regular file"; root Cargo.toml unchanged                                                       |
| `make -n host-tools-ci` / `host-tools`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | no `cargo install` in -ci; 5 in host-tools; help lists both                                                             |
| install-action action.yml at ba5e746                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | `DEFAULT_GITHUB_TOKEN` only when `fallback == 'cargo-binstall'`; inputs passed through env, not spliced into the script |
| Runtimes at each PINS commit (`gh api` action.yml)                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | checkout, rust-cache, upload-artifact, download-artifact, cache/restore and cache/save are all node24                   |
| GitHub default branch                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | `main`: the schedule runs there, and brew-cache's class is `trusted` for `refs/heads/main`                              |

## Non-blocking notes

- **N1, defer** (named task: "CI coverage job thread cap"). The coverage job runs nextest with no `TEST_THREADS` cap, unlike `make check`. That is part of why F3's test is load-sensitive there. Outside this diff.
- **N2, accept.** The same unresolved-path main guard is in five other `scripts/*.mjs` files (see F1). None of them feeds a CI guard.
- **N3, accept.** `host-tools` runs `rustup toolchain install` twice: once itself and once in `host-tools-ci`. It's idempotent.

## Commands run

| command                                                                                                                                        | exit          |
| ---------------------------------------------------------------------------------------------------------------------------------------------- | ------------- |
| `git fetch origin`; `git diff origin/dev...HEAD` (stat, workflows, scripts, lint, docs)                                                        | 0             |
| `node scripts/test-evidence.mjs check --app app --task-doc …049-….md`                                                                          | 1 (reuse: no) |
| `node --test` release-workflow, ci-tools, app-make, release-tag, release-bump, app-related                                                     | 0 (633 pass)  |
| `node --test` readme, oss-files, release-brew-cache                                                                                            | 0 (153 pass)  |
| `make security`                                                                                                                                | 0             |
| `node scripts/claims-scan.mjs`                                                                                                                 | 0 (128 lines) |
| lint probe harness (64 edits on copies of `.github/workflows`)                                                                                 | see Probes    |
| ci-tools, tag-check, bump-version and make -n probes                                                                                           | see Probes    |
| `gh run view` 48115929124 / 48107914613 / 48107908332 / 48062770005; `gh api …/check-runs/<id>/annotations`; `gh api …/actions/jobs/<id>/logs` | 0             |
| `gh api repos/<action>/contents/action.yml?ref=<pin>` (6 actions); `gh api repos/ofsazib/openconnect-ui --jq .default_branch`; `gh cache list` | 0             |
| `git rev-list --count HEAD..origin/dev`                                                                                                        | 0 (0 behind)  |
