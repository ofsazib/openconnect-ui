# 034 — implementation log, round 1

run: quick · risk: high · mode: build · plan review: passed (`034-log-rev-r1-plan2.md`)

## Commands run

| command | exit | SHA |
| --- | --- | --- |
| `node scripts/merge-recheck.mjs --pre-review` | 0 (`continue`) | cc36da9 |
| `make tools-up` | 0 | cc36da9 |
| `make x CMD="cargo fmt --all --check && cargo clippy -p agent -p helper --all-targets --all-features --locked -- -D warnings && cargo nextest run -p agent -p helper --all-features --locked -E 'binary(bundle_check) \| binary(release_check) \| binary(install_script)' && node --test scripts/tests/release-*.test.mjs scripts/tests/app-make.test.mjs"` | 100 (84 / 87 pass; 3 nextest 120 s timeouts under host load 38, listed below) | df4e0b1 |
| `make x CMD="cargo nextest run -p agent -p helper --all-features --locked -E 'test(=check_release_refuses_a_release_helper_without_a_matching_team_id) \| test(=check_release_item_15) \| test(=socket_dir_shapes_on_install_and_uninstall)'"` (the rerun once of the three) | 0 (3 / 3 pass) | df4e0b1 |
| `make x CMD="node --test scripts/tests/release-{assets,bump,cask,install-test,publish,scan,tag,tap,workflow}.test.mjs scripts/tests/app-make.test.mjs"` (run on its own: the nextest run above stopped before its node step) | 0 (204 / 204 pass) | d07a73b (code identical to df4e0b1; only logs and docs changed) |
| `make security-db` (fresh worktree, the one network step) | 0 | df4e0b1 |
| `make security` | 0 (`security: all scanners passed`) | df4e0b1 |
| `node scripts/claims-scan.mjs` | 0 | 9453004 |
| red: new / changed `bundle_check` rows against `HEAD:packaging/{check-bundle.sh,lib.sh}` (pre-change) | 4 / 12 failed (exactly the new and changed rows) | slice 3 (uncommitted) |
| red: `required_min_macos_rows`, `check_release_bundled_minos_against_the_plist` against the pre-change `lib.sh` | 2 / 2 failed | slice 3 (uncommitted) |
| red: `uninstall_wrapper_clears_the_environment` before the `env -i` change | 1 failed | slice 9 (uncommitted) |
| hand check: `brew style`, `brew trust --cask`, `brew audit --cask --strict` on both golden casks in a scratch local tap (Homebrew 7.0.16) | 0 / 0 / 0 | slice 6 |
| `node --test --test-name-pattern=overlapping scripts/tests/release-tap.test.mjs` × 5 (race test repeated) | 0 × 5 | slice 7 |

Files edited: code `.github/workflows/{release,check}.yml`, `Makefile`, `packaging/{bundle,check-bundle,check-release,lib,app-helper-uninstall,release-zip,check-zip}.sh`, `packaging/homebrew/openconnect-ui.rb.in`, `scripts/bump-version.sh`, `scripts/lib/semver.mjs`, `scripts/release/{assets,bump-version,render-cask,scan-logs,tag-check,workflow-lint}.mjs`, `scripts/release/{fetch-run-logs,install-test,publish,tap-push}.sh`; tests `crates/agent/tests/{bundle_check,release_check}.rs`, `crates/agent/tests/support/packaging.rs`, `crates/helper/tests/install_script.rs`, `scripts/tests/release-{assets,bump,cask,install-test,publish,scan,tag,tap,workflow}.test.mjs`, `scripts/tests/fixtures/cask-{sonoma,sonoma-sequoia}.rb`; docs `README.md`, `CHANGELOG.md`, `docs/release.md`, `docs/README.md`, `app.md`, `requirements.md` (D15), `034-log-plan.md` (Test table status). After df4e0b1 only docs changed (`docs/release.md` fork line, the plan's status).

## Not run

| what | why |
| --- | --- |
| preflight, test-related | run level quick |
| the release workflow's CI steps (AC 1–4, 6, 7) | they run only on a `v*` tag push; agents never push tags. The plan review accepted "CI on the first tag; local script tests stand in"; each Test table row names its stand-in |
| `scripts/release/install-test.sh` and `fetch-run-logs.sh` end to end | CI only: sudo, /Applications, the login keychain, the Actions API. `install-test.sh` refuses off CI (tested) |
| flakes (rerun once, passed alone) | `release_check::check_release_item_15`, `release_check::check_release_refuses_a_release_helper_without_a_matching_team_id`, `install_script::socket_dir_shapes_on_install_and_uninstall`: nextest's 120 s terminate under host load 38 (other sessions); none is a race test; the last two are untouched by this task, item 15 lost one row here |

## Class sweep

| finding / pattern | class | siblings checked | fixed / tested |
| --- | --- | --- | --- |
| root script inheriting the caller's env (brew `sudo -E`, plan P2) | privileged script resolving programs through an inherited `PATH` | `app-helper-install.sh` (only via 029's osascript, env `PATH` only, not on the cask path), `helper-install.sh` (`make helper-uninstall` uses `sudo` without `-E`) | `app-helper-uninstall.sh` fixed; `uninstall_wrapper_clears_the_environment` |
| unquoted YAML `on:` parsed as `true` | YAML 1.1 boolean keys in workflow files | `ls .github/workflows`: `check.yml` had it | `check.yml` quoted; the lint refuses key `true` (row "an unquoted on") |
| `${{ }}` inside `run:` | expression injection | every `run:` of `release.yml` and `check.yml` (none) | lint rule + row "an expression inside run" |
| `LSMinimumSystemVersion` constant 13.0 | readers / writers of the plist minimum | `grep -rn LSMinimumSystemVersion packaging crates/agent/tests`: bundle.sh, check-bundle.sh, lib.sh item 15, fixture `bundle()` | all on `required_min_macos`; bundle_check / release_check rows |
| arch set fixed to `x86_64 arm64` | arch checks | check-bundle.sh `check_macho`, lib.sh item 15 warning, bundle.sh `lipo -create` | `release_archs` in all three; `release_arch_rules` |
| a released asset rewritten under a live cask (F2) | outbound writes to pinned data | `publish.sh` (refuses), `tap-push.sh` (no-op when unchanged, G7 newest) | release-publish / release-tap / release-tag rows |

## Notes

| item | note |
| --- | --- |
| top-FAIL 1 (claims) | every claims-list line is cleared below; one narrowed (`docs/release.md` fork line: `scan` still runs in a fork) |
| top-FAIL 2 (§13 / §8 / §8b) | each has its own asserting test or a CI row with its local stand-in (plan Test table) |
| top-FAIL 3 (default branches) | `release_archs` `*)` → exit 2 (test value `ocui-test-arch`); lint unknown job `ocui-test-job`, action `ocui-test/evil`, entry `ocui-test.yml.bak`; render-cask `@OCUI_TEST@`, `--ocui-test-flag`; assets `OpenConnect-UI-<v>-ocui.zip`; publish extra `ocui-test.txt` |
| top-FAIL 4 (hostile reviewer) | (1) AC 4 / AC 7 not run here: CI rows, accepted. (2) `bundle.sh`'s one-slice copy has no direct test (it needs the cargo builds): its output is held by `check-bundle.sh`, which `bundle.sh` runs last and `release_arch_rules` tests, and by `check-zip.sh` in CI. (3) `scan` reads only finished jobs and uncompressed files: written in `scan-logs.mjs`, `fetch-run-logs.sh` and plan Known limit 11 |
| deviation | `scan` permissions `{actions: read, contents: read}` (plan: `actions: read`): it checks out the repo for its scripts; the lint's JOBS table says so |
| deviation | `render-cask.mjs` takes `--bundle-id`; the workflow passes `packaging/app-meta.sh`'s value (from `cargo metadata`) |
| deviation | the template has two depends_on placeholders (`@ARCH_DEPENDS_ON@` after `sha256`, `@DEPENDS_ON@` after `livecheck`): the stanza order `brew style` requires |
| deviation | zips go to `dist/` (an argument of `release-zip.sh`), not `target/release/dist/` |
| deviation | `check.yml` quotes `"on":` so the closed lint passes it; behaviour unchanged |
| finding (Homebrew 7.0.16) | `postflight do … end` fails `brew style` (Cask/InstallSteps): the cask uses `postflight_steps do run "/usr/bin/xattr", args: [..., "{{appdir}}/OpenConnect UI.app"] end` |
| finding (Homebrew 7.0.16) | a non-official tap's cask must be trusted: `brew install --cask ofsazib/tap/openconnect-ui` (full name) trusts it; the `cask` job runs `brew trust --cask` before `brew audit`; README uses the full name |
| test-first | red seen for slices 3 and 9 (above); the other slices are new scripts (a missing script fails every row) |
| orchestrator | the cask's `quit:` stanza and the zap Keychain loop are checked only by `install-test` on the first tag (plan Known limits 8, 12) |

### Claims list

| line | cleared by |
| --- | --- |
| `.github/workflows/release.yml:4` | release-workflow.test.mjs (the lint holds the closed structure it names) |
| `README.md:252` | bundle_check.rs release_arch_rules, min_macos_follows_the_bundled_openconnect |
| `docs/01-technical-specs/07-coding-standards/app.md:182` | bundle_check.rs release_arch_rules / min_macos_*, release_check.rs required_min_macos_rows, check_release_bundled_minos_against_the_plist, release-workflow.test.mjs |
| `docs/release.md:16` | release-workflow.test.mjs (only publish has write; only tap holds TAP_TOKEN; verify if), git-guardrails.mjs (agents push only task/*), release-publish.test.mjs (refusal), release-tag.test.mjs; fork line narrowed in 9453004 |
| `docs/release.md:31` | release-workflow.test.mjs (only publish has write; only tap holds TAP_TOKEN; verify if), git-guardrails.mjs (agents push only task/*), release-publish.test.mjs (refusal), release-tag.test.mjs; fork line narrowed in 9453004 |
| `docs/release.md:37` | release-workflow.test.mjs (only publish has write; only tap holds TAP_TOKEN; verify if), git-guardrails.mjs (agents push only task/*), release-publish.test.mjs (refusal), release-tag.test.mjs; fork line narrowed in 9453004 |
| `docs/release.md:46` | release-workflow.test.mjs (only publish has write; only tap holds TAP_TOKEN; verify if), git-guardrails.mjs (agents push only task/*), release-publish.test.mjs (refusal), release-tag.test.mjs; fork line narrowed in 9453004 |
| `docs/release.md:49` | release-workflow.test.mjs (only publish has write; only tap holds TAP_TOKEN; verify if), git-guardrails.mjs (agents push only task/*), release-publish.test.mjs (refusal), release-tag.test.mjs; fork line narrowed in 9453004 |
| `docs/release.md:51` | release-workflow.test.mjs (only publish has write; only tap holds TAP_TOKEN; verify if), git-guardrails.mjs (agents push only task/*), release-publish.test.mjs (refusal), release-tag.test.mjs; fork line narrowed in 9453004 |
| `docs/release.md:52` | release-workflow.test.mjs (only publish has write; only tap holds TAP_TOKEN; verify if), git-guardrails.mjs (agents push only task/*), release-publish.test.mjs (refusal), release-tag.test.mjs; fork line narrowed in 9453004 |
| `docs/release.md:58` | release-workflow.test.mjs (only publish has write; only tap holds TAP_TOKEN; verify if), git-guardrails.mjs (agents push only task/*), release-publish.test.mjs (refusal), release-tag.test.mjs; fork line narrowed in 9453004 |
| `docs/release.md:76` | release-workflow.test.mjs (only publish has write; only tap holds TAP_TOKEN; verify if), git-guardrails.mjs (agents push only task/*), release-publish.test.mjs (refusal), release-tag.test.mjs; fork line narrowed in 9453004 |
| `docs/release.md:86` | release-workflow.test.mjs (only publish has write; only tap holds TAP_TOKEN; verify if), git-guardrails.mjs (agents push only task/*), release-publish.test.mjs (refusal), release-tag.test.mjs; fork line narrowed in 9453004 |
| `packaging/app-helper-uninstall.sh:7` | install_script.rs uninstall_wrapper_clears_the_environment (env recorded, planted launchctl not resolved) |
| `packaging/app-helper-uninstall.sh:8` | install_script.rs uninstall_wrapper_clears_the_environment (env recorded, planted launchctl not resolved) |
| `packaging/bundle.sh:7` | bundle_check.rs release_arch_rules (G4 values → exit 2), required_min_macos_rows |
| `packaging/bundle.sh:31` | bundle_check.rs release_arch_rules (G4 values → exit 2), required_min_macos_rows |
| `packaging/check-bundle.sh:8` | bundle_check.rs release_arch_rules, min_macos_follows_the_bundled_openconnect |
| `packaging/check-bundle.sh:25` | bundle_check.rs release_arch_rules, min_macos_follows_the_bundled_openconnect |
| `packaging/check-bundle.sh:27` | bundle_check.rs release_arch_rules, min_macos_follows_the_bundled_openconnect |
| `packaging/check-zip.sh:9` | release_check.rs check_zip_accepts_each_arch, check_zip_refusals |
| `packaging/check-zip.sh:11` | release_check.rs check_zip_accepts_each_arch, check_zip_refusals |
| `packaging/lib.sh:63` | release_check.rs required_min_macos_rows (incl. stub vtool minos 14 → exit 1), bundle_check.rs release_arch_rules |
| `packaging/lib.sh:65` | release_check.rs required_min_macos_rows (incl. stub vtool minos 14 → exit 1), bundle_check.rs release_arch_rules |
| `packaging/lib.sh:67` | release_check.rs required_min_macos_rows (incl. stub vtool minos 14 → exit 1), bundle_check.rs release_arch_rules |
| `packaging/lib.sh:68` | release_check.rs required_min_macos_rows (incl. stub vtool minos 14 → exit 1), bundle_check.rs release_arch_rules |
| `scripts/release/assets.mjs:14` | release-assets.test.mjs (sub/, symlink, extra name rows) |
| `scripts/release/bump-version.mjs:6` | release-bump.test.mjs (every refusal asserts files byte-unchanged) |
| `scripts/release/bump-version.mjs:11` | release-bump.test.mjs (every refusal asserts files byte-unchanged) |
| `scripts/release/fetch-run-logs.sh:3` | reworded scope: CI-only glue, runs on the first tag (Not run); `set -e` makes any gh failure exit non-zero |
| `scripts/release/fetch-run-logs.sh:4` | reworded scope: CI-only glue, runs on the first tag (Not run); `set -e` makes any gh failure exit non-zero |
| `scripts/release/fetch-run-logs.sh:6` | reworded scope: CI-only glue, runs on the first tag (Not run); `set -e` makes any gh failure exit non-zero |
| `scripts/release/install-test.sh:2` | release-install-test.test.mjs (off-CI refusal); the checks themselves run on the first tag |
| `scripts/release/install-test.sh:23` | release-install-test.test.mjs (off-CI refusal); the checks themselves run on the first tag |
| `scripts/release/publish.sh:7` | release-publish.test.mjs (absent / 1 / 2 / all 3 / extra / gh failing) |
| `scripts/release/publish.sh:10` | release-publish.test.mjs (absent / 1 / 2 / all 3 / extra / gh failing) |
| `scripts/release/publish.sh:12` | release-publish.test.mjs (absent / 1 / 2 / all 3 / extra / gh failing) |
| `scripts/release/render-cask.mjs:12` | release-cask.test.mjs (unknown and missing placeholder rows) |
| `scripts/release/scan-logs.mjs:6` | release-scan.test.mjs (value never printed, symlinks not followed by lstat walk, missing dir → 2) |
| `scripts/release/scan-logs.mjs:10` | release-scan.test.mjs (value never printed, symlinks not followed by lstat walk, missing dir → 2) |
| `scripts/release/scan-logs.mjs:11` | release-scan.test.mjs (value never printed, symlinks not followed by lstat walk, missing dir → 2) |
| `scripts/release/tag-check.mjs:5` | release-tag.test.mjs (each condition, newest rows) |
| `scripts/release/tag-check.mjs:7` | release-tag.test.mjs (each condition, newest rows) |
| `scripts/release/tag-check.mjs:12` | release-tag.test.mjs (each condition, newest rows) |
| `scripts/release/tap-push.sh:4` | by construction: the script has no reference to TAP_TOKEN (grep -c TAP_TOKEN = header line only) |
| `scripts/release/workflow-lint.mjs:3` | release-workflow.test.mjs (49 rows: each rule, F3 entry shapes, test-defined job and action) |
| `scripts/release/workflow-lint.mjs:8` | release-workflow.test.mjs (49 rows: each rule, F3 entry shapes, test-defined job and action) |
| `scripts/release/workflow-lint.mjs:14` | release-workflow.test.mjs (49 rows: each rule, F3 entry shapes, test-defined job and action) |
| `scripts/release/workflow-lint.mjs:16` | release-workflow.test.mjs (49 rows: each rule, F3 entry shapes, test-defined job and action) |
| `scripts/release/workflow-lint.mjs:17` | release-workflow.test.mjs (49 rows: each rule, F3 entry shapes, test-defined job and action) |
| `scripts/release/workflow-lint.mjs:18` | release-workflow.test.mjs (49 rows: each rule, F3 entry shapes, test-defined job and action) |
| `scripts/release/workflow-lint.mjs:21` | release-workflow.test.mjs (49 rows: each rule, F3 entry shapes, test-defined job and action) |
| `scripts/release/workflow-lint.mjs:79` | release-workflow.test.mjs (49 rows: each rule, F3 entry shapes, test-defined job and action) |
| `scripts/tests/release-assets.test.mjs:2` | test comment describing its own fixture (not a product claim) |
| `scripts/tests/release-bump.test.mjs:135` | test comment describing its own fixture (not a product claim) |
| `scripts/tests/release-install-test.test.mjs:1` | test comment describing its own fixture (not a product claim) |
| `scripts/tests/release-install-test.test.mjs:2` | test comment describing its own fixture (not a product claim) |
| `scripts/tests/release-install-test.test.mjs:3` | test comment describing its own fixture (not a product claim) |
| `scripts/tests/release-publish.test.mjs:20` | test comment describing its own fixture (not a product claim) |
| `scripts/tests/release-tag.test.mjs:163` | test comment describing its own fixture (not a product claim) |
| `scripts/tests/release-tap.test.mjs:3` | test comment describing its own fixture (not a product claim) |
| `scripts/tests/release-tap.test.mjs:133` | test comment describing its own fixture (not a product claim) |
| `scripts/tests/release-workflow.test.mjs:2` | test comment describing its own fixture (not a product claim) |
| `scripts/tests/release-workflow.test.mjs:112` | test comment describing its own fixture (not a product claim) |
