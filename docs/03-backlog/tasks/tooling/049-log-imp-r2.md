# 049 — implementation log, round 2

run: quick · risk: high · mode: fix · size: full · approach: change (F1). Plan: `049-log-plan.md` → _Fix Round 2_.

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`) | a202705e + uncommitted |
| `node --test scripts/tests/ci-tools.test.mjs scripts/tests/app-related.test.mjs scripts/tests/release-brew-lock.test.mjs scripts/tests/release-workflow.test.mjs` | 0 (637 pass, 0 fail, 0 skipped) | 844e904f |
| `node scripts/release/workflow-lint.mjs .github/workflows` | 0 (`3 files ok`) | 844e904f |
| `make x CMD="cargo fmt --all --check && cargo clippy -p ocui-test-support --all-targets -- -D warnings && cargo nextest run -p ocui-test-support budget && cargo nextest list -p helper --test vpnc_wrapper -E 'binary_id(helper::vpnc_wrapper) & test(=refused_dns_env_never_runs_vpnc_script)'"` | 0 (8 of 8 budget tests; the filter lists exactly that one test) | 844e904f |
| `make security` | 0 (`all scanners passed`) | 844e904f |
| `node scripts/claims-scan.mjs` | 0 | 844e904f |
| red check: `node --test scripts/tests/ci-tools.test.mjs` with `scripts/ci-tools.mjs` from a202705e | 1 (11 `start:` rows fail) | a202705e file + new test |

Files edited: `scripts/ci-tools.mjs`, `scripts/tests/ci-tools.test.mjs`, `scripts/release/workflow-lint.mjs`, `scripts/tests/release-workflow.test.mjs`, `.config/nextest.toml`, `crates/test-support/src/budget.rs`, `docs/release.md`, `docs/03-backlog/tasks/tooling/049-log-plan.md`.

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| check.yml dispatch (AC 1 coverage cold after the F3 override) | orchestrator dispatches after the push (spawn prompt) |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| r1 F1 | "am I main" check comparing an unresolved argv[1] with the resolved module path; fail-open default | `grep -n "process.argv\[1\]" scripts/*.mjs scripts/release/*.mjs`: ci-tools (fixed); codemap, claims-scan, test-evidence, stale-paths, write-test-evidence (review N2, accepted, no CI guard); merge-recheck already compares realpaths. Inside ci-tools: the default versions file was also built from the unresolved URL | ci-tools fixed (closed list, default exit 2, default file from the real path); CT `start:` table (12 rows) + stdin row |
| r1 F2 / sec F1 | a refusal message not updated when its constant changed | every literal `say(...)` in workflow-lint.mjs: top-level permissions `{}`, concurrency, tap checkout `with`, build strategy / runs-on, DRIFT, CHECK_ON, APP, COVERAGE (against their constants: hold) | `ON_RULE` built from `ON`; all 16 release.yml `on` rows assert the whole line |
| r1 F3 | a script-driven test over the 120 s default under load | `.config/nextest.toml` overrides vs `SLOW_OVERRIDE_FILTERS` | override + list of six; `slow_overrides_are_the_six_bounded_ones` |

## Notes

| line | cleared by |
| --- | --- |
| scripts/ci-tools.mjs:17-23 (start kinds, closed list; replaces r1 `:74`) | CT `start:` rows (main through symlinked dir / file / relative link / `--preserve-symlinks-main`; refuse through test-defined importer and unresolvable argv[1]; import with no argv[1]) and the stdin row (exit 1) |
| scripts/ci-tools.mjs:11 | CT REFUSED rows (unchanged) |
| scripts/ci-tools.mjs:51 | CT usage and REFUSED rows (unchanged) |
| scripts/tests/ci-tools.test.mjs:110-111 | the `STARTS` table under it |
| scripts/release/workflow-lint.mjs:86-87 (`ON_RULE`) | WF `RELEASE_ON_LINE` rows (wording narrowed: the Monday/Thursday words are literal, tags/branches/cron from ON) |
| .config/nextest.toml:17-21 (six overrides) | `budget::tests::slow_overrides_are_the_six_bounded_ones` |
| .config/nextest.toml (new override comment: 84 rows, 168 wrapper runs, 118.2 s / 120 s) | rows counted in `crates/helper/tests/vpnc_wrapper.rs` (34 shapes × 2 + 5 modes + 1 + 10; `SHELLS` has 2); times from 049-log-rev-r1.md CI table |
| crates/test-support/src/budget.rs:37, :250-253, :316 | same budget test |
| docs/release.md:56-60 (cancelled / replaced main run) | `.github/workflows/release.yml` concurrency `release-${{ github.ref }}`, cancel-in-progress false; lint `DRY_IF` lets workflow_dispatch reach dry-cask and dry-install-test |
| docs/release.md:53, :59 | :53 r1 (WF push-main reach); :59 as above |

| note | for |
| --- | --- |
| Wording fix: ci-tools header r1 "Runs only as a script" replaced by the closed list of start kinds; the stdin / `-e` source limit (exit 1) is stated there | reviewer |
| Hostile probes run: (1) a start that still exits 0 silently with args — none (only `-e` import with no argv[1], by design); (2) stdin / `-e` source → exit 1 ENOENT, tested; (3) `ON_RULE` comment overclaimed "each value from ON" → narrowed | reviewer |
| Task-doc Known limit for the concurrency note: orchestrator (task doc not edited) | orchestrator |
| AC 1 coverage cold still needs the post-push check.yml run | orchestrator |
