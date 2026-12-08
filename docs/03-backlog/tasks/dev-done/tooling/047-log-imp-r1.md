# 047 — implementer round 1

run: quick · risk: normal · mode: build · plan: `047-log-plan.md` (review passed: `047-log-rev-r1-plan2.md`)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `make x CMD="node --test scripts/tests/release-workflow.test.mjs scripts/tests/app-test.test.mjs scripts/tests/oss-files.test.mjs scripts/tests/readme.test.mjs scripts/tests/third-party-notices.test.mjs"` (red run, before the code) | 2 (all new rows red; the real-workflows rows red on the new coverage job) | 4b75bb55 + uncommitted |
| `make x CMD="cargo fmt --all --check && cargo clippy -p agent --all-targets --all-features -- -D warnings && cargo nextest run -p agent --all-features --lib -E 'test(/screenshots::\|render_tests::/)' && node --test scripts/tests/oss-files.test.mjs scripts/tests/readme.test.mjs scripts/tests/third-party-notices.test.mjs scripts/tests/app-test.test.mjs scripts/tests/release-workflow.test.mjs"` (final) | 0 (Rust 4/4; node 423/423) | a07d976c |
| `OCUI_WRITE_SCREENSHOTS=1 make x CMD="cargo nextest run -p agent --all-features --lib --run-ignored only -E 'test(write_readme_screenshots)'"` | 0 (4 PNGs: popover 760×720, settings 2240×1440) | 3c1a699c − screenshots commit, before its clippy-only refactor |
| `make security` | 2: `cargo audit`, `cargo audit (crates/it)`, `cargo deny`, `cargo deny (crates/it)` failed — KF-017 (stale `crates/it/Cargo.lock`) and KF-018 (RUSTSEC-2026-0649 `serde_json` 1.0.154, same on `origin/dev`); gitleaks (commits, tree), osv-scanner, semgrep passed | a07d976c |
| `make security` with `crates/it/Cargo.lock` regenerated in the tree (uncommitted, reverted after) | 2: only the advisory KF-018; `bans ok, licenses ok, sources ok` for both lock files | 3c1a699c + uncommitted |
| `make security-db` | 2 (KF-017) at 3c1a699c; 0 with the lock regenerated (uncommitted, reverted) | 3c1a699c |
| `lychee --offline --no-progress README.md CONTRIBUTING.md docs/user-guide.md SECURITY.md CODE_OF_CONDUCT.md THIRD_PARTY_NOTICES.md .github/pull_request_template.md` (lychee 0.24.2, brew) | 0 (341 total, 0 errors) | a07d976c |
| `actionlint .github/workflows/*.yml` (1.7.12, brew) | 0 | a07d976c |
| AC 6 check: `git diff origin/dev -- README.md` removed lines vs `docs/user-guide.md` lines (inline node, plan row AC 6) | 0 (310 removed lines, 3 E1 exceptions, 0 missing) | 3c1a699c + uncommitted |
| AC 7 greps over the 30 added/changed non-PNG files: email shape; URL hosts | emails: 1 hit, the regex comment `x@host.tld` in `oss-files.test.mjs:72`; hosts outside the plan's list: `gitlab.com` (vpnc-scripts, crate repos), `www.infradead.org` (openconnect upstream), `www.conventionalcommits.org`, `x` (test fixtures) — all public project hosts, no VPN host | 3c1a699c |
| `node scripts/third-party-notices.mjs --check` | 0 | a07d976c |
| `node scripts/merge-recheck.mjs --pre-review` | 0 `continue` | 43389fe0 |
| `node scripts/claims-scan.mjs` | 0 | a07d976c |
| `gh workflow run check.yml --ref task/047-open-source-readiness` → run 47788315557; `gh run watch --exit-status`; `gh run view --json jobs`; `gh run view --log-failed` | 1: `app` failure, `coverage` failure, both at `install the pinned host tools` (KF-017) | 81e88c70 |

Files edited: `LICENSE`, `THIRD_PARTY_NOTICES.md`, `CODE_OF_CONDUCT.md`, `CONTRIBUTING.md`, `SECURITY.md`, `README.md`, `codecov.yml`, `.github/workflows/check.yml`, `.github/ISSUE_TEMPLATE/{bug_report,feature_request,config}.yml`, `.github/pull_request_template.md`, `docs/user-guide.md`, `docs/assets/{popover,settings}-{dark,light}.png`, `docs/README.md`, `docs/release.md`, `docs/01-technical-specs/07-coding-standards/app.md`, `docs/03-backlog/known-failures.md`, `scripts/third-party-notices.mjs`, `scripts/app-test.sh`, `scripts/release/workflow-lint.mjs`, `scripts/tests/{oss-files,readme,third-party-notices,app-test}.test.mjs`, `scripts/tests/release-workflow.test.mjs`, `crates/agent/Cargo.toml`, `Cargo.lock`, `crates/agent/src/ui/{mod,render_tests,screenshots}.rs`, `crates/agent/tests/tray_quit.rs`.

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| `make check` (§13 line) | run level quick |
| `make security` exit 0 | KF-017 and KF-018, both on `origin/dev` (rows added in 43389fe0); not this task's diff |
| F1 dispatched run green | run 47788315557 (headSha 81e88c70): both jobs `failure` at step 2 `make host-tools` → `make security-db` → "cannot update the lock file …/crates/it/Cargo.lock because --locked was passed" (KF-017), after ~17 min of tool installs; the coverage test step and the Codecov upload were skipped, so neither the whole suite under `--lcov` nor the tokenless upload has run on a runner. Not rerun at a07d976c (that commit only rewords a check.yml comment; the failure is upstream of it) |
| fork-PR upload, forced Codecov outage, release dry run | QA (need a fork, an outage, `gh workflow run release.yml`); `release.yml` unchanged |

## Class sweep

| finding | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| codecov-action allowed outside OTHER_ACTIONS (G1) | third-party action in a non-release workflow | `checkOther` jobs of every non-release file, `check.yml` job `app`, a new `other.yml`, workflow-level `env` / `defaults` | 17 refused rows + allowed copy (`release-workflow.test.mjs`, `refused (G1): …`) |
| link checker kinds (F3) | classification with an open default | constructs C (6), kinds K (https, #, path, every other) | 19 `link kind:` rows; real files: README, CONTRIBUTING, CODE_OF_CONDUCT, SECURITY, THIRD_PARTY_NOTICES, user guide |
| notices stale after a dev-dependency feature (found by G2's own test) | cargo metadata feature unification | the generated count sentence, the script header | regenerated; sentence narrowed (81e88c70); `the real notices are current` |
| README section content (F4) | per-section required items | 29 SECTION_CONTENT items | one red-side subtest per item |

## Notes

| line | cleared by |
| --- | --- |
| `.github/workflows/check.yml:6` a failed upload does not fail the job | `fail_ci_if_error: false`, G1 row `refused (G1): fail_ci_if_error: true` |
| `codecov.yml:1` a drop never fails a status check | `informational: true` (Codecov's documented meaning), project and patch |
| `CONTRIBUTING.md:30,43-44,82` never commit / must pass / every AC gets a test / never paste | contributor rules (instructions), not claims about code; gitleaks in `make security` |
| `CONTRIBUTING.md:49` the invariants list | a summary of `AGENTS.md`, linked |
| `CONTRIBUTING.md:59-61` failed upload doesn't fail the job; `app` doesn't depend on coverage | G1 rows (`fail_ci_if_error`, `needs: [app]`), `the app job neither needs nor is needed by coverage` |
| `CONTRIBUTING.md:63-64` tokenless uploads need Global Upload Token = Not required | Known limit 8 (Codecov docs, review F5) |
| `README.md:76` every command takes `--json` | `crates/cli/src/args.rs` `#[arg(long, global = true)] json` (moved wording of the old README) |
| `README.md:112` the Helper serves only its XPC Mach service | moved from the old README (task 030.02, `make helper-imports`) |
| `README.md:126-131` Helper command set, Keychain-only credentials | worded as the project's rules from `AGENTS.md`, "held by review and by the tests the coding standards list" |
| `SECURITY.md:5,11` only the latest release gets fixes | maintainer policy |
| `SECURITY.md:41-42` scope items | a scope list, not a guarantee |
| `THIRD_PARTY_NOTICES.md:12` every bundled file | `packaging/bundle-openconnect.sh` writes that table (`packaging/third-party-header.md`, task 031) |
| `THIRD_PARTY_NOTICES.md:28-31` stale file fails `make test`; cargo deny checks licences | `third-party-notices.test.mjs` › `the real notices are current`; `deny.toml` `[graph] targets` + `[licenses]` |
| `app.md:194` the coverage job must equal COVERAGE | G1 rows |
| CODE_OF_CONDUCT.md (8 lines), docs/user-guide.md | Contributor Covenant 2.1 text; user guide lines moved verbatim from the README (AC 6) |
| Known limit (new, for §8) | `cargo metadata` unifies features with dev-dependencies, so the notices' crate list can include crates only test builds compile (12 added by egui_kittest's `wgpu` feature: e.g. `allocator-api2`, `gpu-allocator`); stated in the generated sentence |
| Plan deviation | `settings_state` (render_tests) was folded into `settings_state_of(&[Profile], tab)`; harness builders take `&[Profile]` and a pixels-per-point (clippy `needless_pass_by_value`); `Shot` variants boxed (`large_enum_variant`) |
| Plan deviation | the bug form's version hint is `ocui --version` or Finder Get Info (the Settings window has no About) |
| Plan red-side | `screenshot_data_is_the_demo_profile_only` was new with the list-taking builders, so its red state was not run separately |
| For the orchestrator | KF-017 (stale `crates/it/Cargo.lock`, 2 lines) breaks `make security-db`, so `make host-tools`, so both `check.yml` jobs; KF-018 fails `cargo audit` / `cargo deny`. Both need their own task before the F1 gate can go green |
