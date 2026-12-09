# 049 — review, round 2

verdict: PASS
mode: normal
pass_sha: f681b983cf1ea2697876a96a75790bfd258a87aa

run: quick · risk: high · security_sensitive: true. I did not run the full gate, by policy. I also did not run `test-related`, because the run level is quick and the orchestrator ruled it out. The review covers the diff, with extra depth on the changes since r1 (`git diff 209c68d7 HEAD`). I re-checked r1 F1–F4 and sec F1.

The verdict covers the code and the tests. The two CI-evidence rows below are still **open**: AC 1 coverage cold and AC 3 release dry run. Their runs had not finished. The orchestrator decides on them.

## 4.0 reuse (app)

reuse: no
reason: no report: .test-evidence.json is missing (condition 1)
retried: (none)

## New tests (4.1) and 4.2

- `node --test` on release-workflow, ci-tools, app-make, release-tag, release-bump, app-related, release-brew-lock, readme, oss-files and release-brew-cache: 919 of 919 passed, 0 skipped.
- `node scripts/release/workflow-lint.mjs .github/workflows`: exit 0, "3 files ok".
- `make x CMD="cargo fmt --all --check && cargo clippy -p ocui-test-support --all-targets -- -D warnings && cargo nextest run -p ocui-test-support budget && cargo nextest list … -E '<the new filter>'"`: exit 0.
  - The budget tests passed (8 of 8), including `slow_overrides_are_the_six_bounded_ones`.
  - The new filter lists exactly `helper::vpnc_wrapper refused_dns_env_never_runs_vpnc_script`.
- `make security`: exit 0, "all scanners passed".
- 4.2 `test-related`: not run (run level quick).

## Earlier findings

| r1 finding                                                   | status               | evidence                                                                                                                                                                                                             |
| ------------------------------------------------------------ | -------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1 ci-tools.mjs fails open through a symlinked path          | closed               | `startedAs` compares realpaths on both sides. Its default is `refuse` (exit 2). The default `tools.versions` path comes from the real path. 12 CT `start:` rows and a stdin row passed. My sibling probes are below. |
| F2 / sec F1 release.yml `on` message leaves out the schedule | closed               | `ON_RULE` is built from `ON`. All 16 `on` rows assert the whole line. 6 probes printed the new line (table below).                                                                                                   |
| F3 coverage cold timeout on vpnc_wrapper                     | code closed; CI open | The override (60 s × 5) is in the closed list of 6, and the budget test asserts it. The coverage job of run 48124540873 was **queued** (no runner) when I read it.                                                   |
| F4 [process] claims rows                                     | closed               | `049-log-proc-r1.md`. The imp-r2 Notes replace the old `ci-tools.mjs:74` row with rows for `:17-23`, `:11` and `:51`. I checked each line against the code and the probes.                                           |
| sec note (the schedule replaces a pending main run)          | closed (docs)        | The `docs/release.md` step 4 recovery is true. `DRY_IF` lets `workflow_dispatch` reach dry-cask and dry-install-test (release.yml:285, :348). The task doc §8 has the known limit.                                   |

r1 F1 sibling rows and their permanent tests:

- Covered by CT rows:
  - symlinked file;
  - symlinked dir;
  - unknown job through a symlinked dir;
  - `--preserve-symlinks-main`.
- The "copy under `/tmp`" row is the same mechanism (argv[1] goes through a symlinked ancestor). The CT symlinked-dir rows cover it. On macOS the CT rows also run under `os.tmpdir()`, which is `/var/…` → `/private/var/…`.

## CI evidence (read-only; nothing dispatched)

| Row                                       | Run / job                                     | Result                                                                                                                    |
| ----------------------------------------- | --------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| AC 1 coverage cold, after the F3 override | run 48124540873 at f681b983, job 147683896177 | **open**: queued (no runner assigned) when read                                                                           |
| AC 1 app cold at f681b983                 | same run, job 147683896934                    | **open**: in progress. r1 measured 28 min 45 s at 209c68d7, and round 2 changed no app-job input apart from nextest.toml. |
| AC 3 release dry run (no Node 20)         | run 48107914613 (round-1 code, 0af8fbb8)      | **open**: verify succeeded; build arm64 was cancelled (no runner); build x86_64 was still in progress                     |
| AC 1 warm                                 | —                                             | open until after merge (N1 from the plan review, accepted)                                                                |

## Findings

None blocking.

## Probes (new in round 2; all passed)

| Probe                                                                                                                                               | Result                                                                                                            |
| --------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| ci-tools through a chain of two dir symlinks, `app`                                                                                                 | prints the list                                                                                                   |
| ci-tools through a chain of two dir symlinks, `bogus`                                                                                               | exit 2, usage                                                                                                     |
| symlinked file, `coverage`                                                                                                                          | prints the list                                                                                                   |
| hard link in a temp dir (no `lib/` beside it)                                                                                                       | exit 1, ERR_MODULE_NOT_FOUND (loud)                                                                               |
| full copy under `/tmp`, and the same copy under `/private/tmp`                                                                                      | prints the list both times                                                                                        |
| case-variant path `SCRIPTS/Ci-Tools.mjs` (APFS is case-insensitive)                                                                                 | prints the list                                                                                                   |
| `SCRIPTS/CI-TOOLS.MJS`                                                                                                                              | exit 1, unknown extension (loud)                                                                                  |
| `scripts/./ci-tools.mjs`, `scripts//ci-tools.mjs nope`                                                                                              | list; exit 2                                                                                                      |
| `--preserve-symlinks --preserve-symlinks-main` symlinked file                                                                                       | exit 1, module not found (loud)                                                                                   |
| `NODE_OPTIONS=--preserve-symlinks-main` through a symlinked dir                                                                                     | prints the list                                                                                                   |
| `app extra extra`; no args                                                                                                                          | exit 2, usage                                                                                                     |
| `--import ci-tools.mjs -e 1`                                                                                                                        | exit 0, nothing printed. This is the documented `import` kind (argv[1] undefined); no CI step starts it that way. |
| `--import ci-tools.mjs` in front of another script's main                                                                                           | exit 2 "not started as node scripts/ci-tools.mjs"                                                                 |
| `>> $GITHUB_OUTPUT`-style append, `coverage`                                                                                                        | `tools=cargo-nextest@0.9.152,cargo-llvm-cov@0.9.2`                                                                |
| release.yml `on` with the schedule removed, a second cron, a daily cron, `cron` as a map instead of a list, `workflow_call` added, a `timezone` key | each refused with the full `ON_RULE` line naming the Mon/Thu cron                                                 |
| release.yml unchanged                                                                                                                               | "3 files ok"                                                                                                      |
| claims-scan lines on the round-2 diff (ci-tools.mjs:11, :21, :51; nextest.toml:18, :20; release.md:53, :59; workflow-lint ON_RULE)                  | each holds, as the imp-r2 Notes say                                                                               |

## Non-blocking notes

- **accept.** ci-tools imported by another script now exits 2. That is by design: the closed start list, and nothing imports it. app-related's `-e` import loop still passes.
- **accept.** On a Linux runner, `os.tmpdir()` is not a symlink. The CT rows still cover the symlinked-ancestor shape through `scriptslink`.

## Commands run

| command                                                                                                                                                                                      | exit          |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------- |
| `git fetch origin`; `git diff --stat origin/dev...HEAD`; `git diff 209c68d7 HEAD -- scripts .config crates docs/release.md`                                                                  | 0             |
| `node scripts/test-evidence.mjs check --app app --task-doc …049-….md`                                                                                                                        | 1 (reuse: no) |
| `node --test` (10 test files above)                                                                                                                                                          | 0 (919 pass)  |
| `node scripts/release/workflow-lint.mjs .github/workflows`                                                                                                                                   | 0             |
| `make tools-up`; `make x CMD="cargo fmt … && cargo clippy -p ocui-test-support … && cargo nextest run -p ocui-test-support budget && cargo nextest list -p helper --test vpnc_wrapper -E …"` | 0             |
| ci-tools start probes (temp dirs under /tmp, deleted)                                                                                                                                        | as listed     |
| workflow-lint `on` mutation probes (copies under /tmp, deleted)                                                                                                                              | as listed     |
| `make security`                                                                                                                                                                              | 0             |
| `node scripts/claims-scan.mjs`                                                                                                                                                               | 0             |
| `gh run view 48124540873`, `gh run view 48107914613` (read-only)                                                                                                                             | 0             |
